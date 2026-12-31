//! A finished recording written again with channels worked out from its own: as if it had been
//! converted with them, its sidecar along, and what can't be done refused.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use escapement_tickwave_format::decode::Index;
use escapement_tickwave_format::header::{ChannelHeader, Header};
use escapement_tickwave_format::model::{
    Analog, Break, Channel, ChannelData, Digital, Gap, Ratio, Recording, Samples, Shaping, Source,
    SourceFormat,
};
use escapement_tickwave_format::verify::verify;
use escapement_tickwave_import::convert::{self, Pass, Progress, Settings, Step};
use escapement_tickwave_import::derive::{Derive, Rule};
use escapement_tickwave_import::merge::worked::{Change, worked};
use escapement_tickwave_import::merge::{self, Error, Input, InputSettings};
use escapement_tickwave_import::recording::{open, read};

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

type Files = BTreeMap<String, String>;

/// `file` with `change` made, called `new.tickwave`, its sidecar `files`: read whole again, each
/// channel's overview and the content id worked out anew.
fn changed(
    file: &[u8],
    files: Option<&Files>,
    change: &Change,
) -> Result<(Vec<u8>, Header), Error> {
    let mut input = Input::read(Arc::new(file.to_vec()), "old")?;
    if files.is_some() {
        input.bundled = files.cloned();
    }
    let mut out = Cursor::new(Vec::new());
    worked(input, change, "new.tickwave", &Quiet, &mut out)?;
    let out = out.into_inner();
    let (header, recording) = read(Arc::new(out.clone())).unwrap();
    verify(&out[..], recording).unwrap();
    Ok((out, header))
}

fn sensor(name: &str, from: &str) -> Derive {
    Derive {
        name: name.into(),
        rule: Rule::Sensor {
            from: from.into(),
            output: "100 mV".into(),
            reading: "1 mA".into(),
            zero: Some("3 mV".into()),
        },
    }
}

fn power(name: &str, a: &str, b: &str) -> Derive {
    let from = [a.into(), b.into()];
    Derive {
        name: name.into(),
        rule: Rule::Power { from },
    }
}

fn adding(add: Vec<Derive>) -> Change {
    Change {
        add,
        ..Change::default()
    }
}

fn removing(name: &str) -> Change {
    Change {
        remove: vec![name.into()],
        ..Change::default()
    }
}

/// Two voltages on one grid, one on it but for a break, and a clock with a gap.
fn capture() -> Recording {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let channel = |name: &str, data| Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data,
        shaping: Shaping::default(),
    };
    let analog = |name: &str, breaks: Vec<Break>| {
        // Alike in stretches, which each zstd level finds others of.
        let mut rng = fastrand::Rng::with_seed(41);
        let mut codes: Vec<u8> = (0..500).map(|_| rng.u8(..)).collect();
        while codes.len() < 4_000 {
            let from = rng.usize(..codes.len() - 40);
            codes.extend_from_within(from..from + rng.usize(3..40));
        }
        codes.truncate(4_000);
        let samples = codes.into_iter().map(|code| f32::from(code) / 1000.0);
        channel(
            name,
            ChannelData::Analog(Analog {
                unit: "V".into(),
                first: 0,
                phase: None,
                period: Ratio::integer(10).unwrap(),
                count: 4_000,
                breaks,
                lost_before: 0,
                lost_after: 0,
                significant: Some(3),
                samples: Samples::F32(Box::new(samples)),
            }),
        )
    };
    let clock = Digital {
        initial: false,
        end: 40_010,
        count: 3_000,
        edges: Box::new((0..3_000).map(|k| 9 + 7 * k)),
        gaps: vec![Gap {
            from: 30_000,
            to: 31_000,
            level: false,
        }],
    };
    Recording {
        timebase,
        length: 40_010,
        channels: vec![
            analog("VDD", Vec::new()),
            channel("CLK", ChannelData::Digital(clock)),
            analog("VSENSE", Vec::new()),
            analog("LATE", vec![Break::new(99, 995, 0)]),
        ],
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Vcd, timebase)],
    }
}

fn converted(derived: Vec<Derive>) -> (Vec<u8>, Header) {
    let settings = Settings {
        title: Some("A supply".into()),
        derived,
        // Not what a new file is written at, so that a block written again has other bytes.
        level: 1,
        ..Settings::default()
    };
    let mut out = Cursor::new(Vec::new());
    let made = convert::convert(&|| Ok(capture()), &settings, &Quiet, &mut out).unwrap();
    (out.into_inner(), made.header)
}

/// Two of them on one axis, the second 5 us later and cut at both ends.
fn merged() -> Vec<u8> {
    let (file, _) = converted(vec![sensor("I", "VSENSE")]);
    let open = || {
        (["early", "late"].iter())
            .map(|stem| Input::read(Arc::new(file.clone()), *stem))
            .collect()
    };
    let kept = ["VDD", "CLK", "VSENSE", "LATE"].map(|name| {
        let to = Some("30 ms".to_owned());
        (format!("late/{name}"), Some("2 ms".to_owned()), to)
    });
    let settings = merge::Settings {
        inputs: vec![
            InputSettings::default(),
            InputSettings {
                align: Some("5 us".into()),
                ..InputSettings::default()
            },
        ],
        keeps: kept.into(),
        ..merge::Settings::default()
    };
    let mut out = Cursor::new(Vec::new());
    merge::merge(&open, &settings, &Quiet, &mut out).unwrap();
    out.into_inner()
}

/// Each channel's frames, in order.
fn frames(file: &[u8]) -> Vec<Vec<&[u8]>> {
    let index = Index::of_file(file).unwrap();
    let frame = |row: u64, len: u32| &file[row as usize..][..len as usize];
    (index.blocks.iter())
        .map(|blocks| {
            (blocks.iter())
                .map(|b| frame(b.row.offset, b.row.length))
                .collect()
        })
        .collect()
}

#[test]
fn a_channel_added_later_gives_the_recording_a_conversion_with_it_does() {
    let (file, before) = converted(Vec::new());
    let both = vec![sensor("I", "VSENSE"), power("P", "VDD", "I")];
    let (_, with) = converted(both.clone());
    let (added, header) = changed(&file, None, &adding(both)).unwrap();
    assert_eq!(header, with);
    // Those with no gap and no break keep their blocks as they were.
    let (was, is) = (frames(&file), frames(&added));
    for (c, channel) in header.channels.iter().enumerate() {
        if ["VDD", "VSENSE"].contains(&channel.name.as_str()) {
            assert_eq!(was[c], is[c], "{}", channel.name);
        }
    }

    // One at a time: a power takes the reading that is there already.
    let (first, _) = changed(&file, None, &adding(vec![sensor("I", "VSENSE")])).unwrap();
    let (_, second) = changed(&first, None, &adding(vec![power("P", "I", "VDD")])).unwrap();
    assert_eq!(second.content_id, with.content_id);

    // Taken out again, the recording is the one it was.
    let one = changed(&added, None, &removing("P")).unwrap().0;
    let (_, none) = changed(&one, None, &removing("I")).unwrap();
    assert_eq!(none, before);
}

/// The recordings in the repository, moved, trimmed, merged, with gaps, breaks, losses and notes: as
/// they were, where nothing is asked.
#[test]
fn nothing_else_of_a_recording_changes() {
    let files = [
        "burst",
        "energy",
        "identify-jtag",
        "identify-swd",
        "leading-gap",
        "middle-gap",
        "overlaid",
        "paged-gaps",
        "phased",
        "session50-cut",
        "swd50-cut",
    ];
    let files = files.map(|name| {
        let path = format!("../../web/fixtures/{name}.tickwave");
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path);
        (name, std::fs::read(path).unwrap())
    });
    for (name, file) in files.into_iter().chain([("a merge", merged())]) {
        let was = open(Arc::new(file.clone())).unwrap();
        let (new, header) = changed(&file, None, &Change::default()).unwrap();
        assert_eq!(header.content_id, was.header.content_id, "{name}");
        // And what the content id leaves out, but for how the file is laid out.
        let about = |h: &Header| (h.title.clone(), h.meta.clone(), h.sources.clone());
        assert_eq!(about(&header), about(&was.header), "{name}");
        for (is, was) in header.channels.iter().zip(&was.header.channels) {
            assert_eq!(is.coding(), was.coding(), "{name}: {}", is.name);
            let names = |c: &ChannelHeader| (c.name.clone(), c.source_name.clone());
            assert_eq!(names(is), names(was), "{name}");
        }
        let is = open(Arc::new(new)).unwrap();
        let notes = |files: Option<Files>| files.map_or(0, |files| files.len());
        assert_eq!(notes(is.bundled), notes(was.bundled), "{name}");
    }
}

const HAND: &str = r#"# What the file says of itself.
format = "tickwave-annotations/1"
recording = "old.tickwave" # its name
recording_id = "ID"
include = ["old.dec.jsonl"]

[[annotation]]
id = "dip" # by hand
start = "1.5 ms"
end = 2000
channels = ["VDD"]
label = "The supply dips"
"#;

fn sidecar(id: &str, more: &str) -> Files {
    let head =
        format!(r#"{{"format":"tickwave-annotations/1","source":"dec","recording_id":"{id}"}}"#);
    let line = r#"{"id":"a","start":10,"end":20,"label":"one"}"#;
    Files::from([
        ("old.annotations.toml".into(), HAND.replace("ID", id) + more),
        ("old.dec.jsonl".into(), format!("{head}\n{line}\n")),
    ])
}

/// A file whose lines end in CRLF keeps those ends, in a text over several lines too.
#[test]
fn a_sidecars_line_ends_stay() {
    let (file, header) = converted(Vec::new());
    let more = "text = \"\"\"Two\nlines\"\"\"\n";
    let mut files = sidecar(&header.content_id.to_string(), more);
    let hand = files.get_mut("old.annotations.toml").unwrap();
    *hand = hand.replace('\n', "\r\n");
    let was = hand.matches("\r\n").count();
    let change = adding(vec![sensor("I", "VSENSE")]);
    let (new, _) = changed(&file, Some(&files), &change).unwrap();
    let files = open(Arc::new(new)).unwrap().bundled.unwrap();
    let hand = &files["new.annotations.toml"];
    let all = hand.matches('\n').count();
    assert_eq!((hand.matches("\r\n").count(), all), (was, was), "{hand:?}");
}

#[test]
fn the_sidecar_comes_along_and_names_the_new_recording() {
    let (file, header) = converted(Vec::new());
    let id = header.content_id.to_string();
    let (new, header) = changed(
        &file,
        Some(&sidecar(&id, "")),
        &adding(vec![sensor("I", "VSENSE")]),
    )
    .unwrap();
    let now = header.content_id.to_string();
    assert_ne!(now, id);
    let files = open(Arc::new(new)).unwrap().bundled.unwrap();
    let want = HAND.replace("ID", &now).replace("old.", "new.");
    assert_eq!(files["new.annotations.toml"], want);
    let lines: Vec<&str> = files["new.dec.jsonl"].lines().collect();
    assert!(
        lines[0].contains(&now) && !lines[0].contains(&id),
        "{}",
        lines[0]
    );
    let line: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(
        (line["id"].as_str(), line["start"].as_i64()),
        (Some("a"), Some(10))
    );
    assert_eq!((files.len(), lines.len()), (2, 2));
}

#[test]
fn one_that_the_notes_name_isnt_taken_out() {
    let (file, header) = converted(vec![sensor("I", "VSENSE"), power("P", "VDD", "I")]);
    let on_i = r#"
[[annotation]]
id = "peak"
start = 30
channels = ["I"]
label = "The most it takes"
"#;
    let files = sidecar(&header.content_id.to_string(), on_i);
    let why = |change: Change| {
        changed(&file, Some(&files), &change)
            .unwrap_err()
            .to_string()
    };
    let named = why(removing("I"));
    assert!(
        named.starts_with("the recording's notes still name I: ") && named.contains("\"I\""),
        "{named}"
    );
    changed(&file, Some(&files), &removing("P")).unwrap();
    assert_eq!(
        why(removing("VDD")),
        r#""VDD" isn't a channel worked out from others"#
    );
}

#[test]
fn a_digital_one_that_a_note_and_a_decoder_name_can_be_made_again() {
    let between = |name: &str, high: &str| Derive {
        name: name.into(),
        rule: Rule::Levels {
            from: "VDD".into(),
            low: "1 V".into(),
            high: high.into(),
        },
    };
    let (file, header) = converted(vec![between("UP", "2 V")]);
    let on_it = r#"
[[annotation]]
id = "rise"
start = 30
channels = ["UP"]
label = "It comes up"

[[decode]]
id = "uart"
decoder = "uart"
version = 1
inputs = { line = "UP" }
"#;
    let files = sidecar(&header.content_id.to_string(), on_it);
    let instead = |by: Derive| Change {
        add: vec![by],
        ..removing("UP")
    };
    let (new, header) = changed(&file, Some(&files), &instead(between("UP", "3 V"))).unwrap();
    let levels = header.channels.last().unwrap().shaping.levels.as_ref();
    assert_eq!(levels.map(|l| (&*l.low, &*l.high)), Some(("1", "3")));
    let files_now = open(Arc::new(new)).unwrap().bundled.unwrap();
    let hand = &files_now["new.annotations.toml"];
    assert!(hand.contains("It comes up") && hand.contains(r#"line = "UP""#));
    // Not under another name, nor as an analog channel, which has no edges to name.
    for by in [between("DOWN", "3 V"), sensor("UP", "VSENSE")] {
        let refused = changed(&file, Some(&files), &instead(by)).unwrap_err();
        assert!(matches!(refused, merge::Error::StillNamed { .. }));
    }
}

#[test]
fn what_cant_be_worked_out_is_refused() {
    let (file, _) = converted(vec![sensor("I", "VSENSE")]);
    let why = |add| {
        changed(&file, None, &adding(vec![add]))
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        why(sensor("I", "VDD")),
        "I: there are two channels by this name"
    );
    assert_eq!(
        why(sensor("CLK", "VDD")),
        "CLK: there are two channels by this name"
    );
    assert_eq!(why(sensor("J", "CLK")), "J: CLK is digital");
    assert_eq!(
        why(sensor("J", "I")),
        "J: I is worked out too, and only power takes such a channel, one that is a sensor's"
    );
    let apart = Derive {
        name: "D".into(),
        rule: Rule::Difference {
            from: ["VDD".into(), "LATE".into()],
        },
    };
    assert_eq!(
        why(apart),
        "D: VDD and LATE weren't sampled at the same times"
    );
}

#[test]
fn a_damaged_block_is_refused_before_anything_is_written() {
    let (mut file, _) = converted(Vec::new());
    let index = Index::of_file(&file).unwrap();
    for (c, blocks) in index.blocks.iter().enumerate() {
        let row = &blocks[0].row;
        let middle = row.offset as usize + row.length as usize / 2;
        file[middle] ^= 0x10;
        let input = Input::read(Arc::new(file.clone()), "old").unwrap();
        let mut out = Cursor::new(Vec::new());
        let got = worked(input, &Change::default(), "new.tickwave", &Quiet, &mut out);
        assert!(matches!(got, Err(Error::Read(_))), "channel {c}");
        assert!(out.into_inner().is_empty());
        file[middle] ^= 0x10;
    }
}

#[test]
fn alone_it_has_only_what_it_is_worked_out_from() {
    let (file, header) = converted(vec![sensor("I", "VSENSE")]);
    let files = sidecar(&header.content_id.to_string(), "");
    let alone = |add| Change {
        alone: true,
        ..adding(add)
    };
    let names = |header: &Header| -> Vec<String> {
        let stored = header.channels.iter().map(|c| c.name.clone());
        stored
            .chain(header.derived.iter().map(|d| d.name.clone()))
            .collect()
    };
    let (new, header) = changed(&file, Some(&files), &alone(vec![sensor("J", "VSENSE")])).unwrap();
    assert_eq!(names(&header), ["VSENSE", "J"]);
    assert_eq!(header.length, 40_010);
    assert!(open(Arc::new(new)).unwrap().bundled.is_none());
    let both = vec![sensor("I2", "VSENSE"), power("P", "VDD", "I2")];
    let (_, header) = changed(&file, None, &alone(both)).unwrap();
    assert_eq!(names(&header), ["VDD", "VSENSE", "I2", "P"]);
    // Of a merge, one of each source's too, as few blocks as there are.
    let merged = merged();
    let has = open(Arc::new(merged.clone())).unwrap().header;
    let (_, header) = changed(&merged, None, &alone(vec![sensor("J", "late/VDD")])).unwrap();
    assert_eq!(names(&header), ["VDD", "late/VDD", "J"]);
    let axis = |h: &Header| (h.timebase, h.length, h.sources.clone());
    assert_eq!(axis(&header), axis(&has));
    // From a reading it has already, which stays behind.
    let (_, header) = changed(&file, None, &alone(vec![power("P", "VDD", "I")])).unwrap();
    assert_eq!(names(&header), ["VDD", "VSENSE", "P"]);
}
