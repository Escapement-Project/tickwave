//! A stretch of a recording as one of its own: its channels as a merge cuts them, and its sidecar,
//! each file worked by hand from ANNOTATIONS.md.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::ops::Range;
use std::sync::Arc;

use escapement_tickwave_format::annotations::{self, Included};
use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Digital, Kept, Ratio, Recording, Samples, Shaping, Source,
    SourceFormat,
};
use escapement_tickwave_format::verify::verify;
use escapement_tickwave_import::convert::{Pass, Progress, Step};
use escapement_tickwave_import::merge::trim::{Trimmed, trim};
use escapement_tickwave_import::merge::{Error, Input, Note, expected};
use escapement_tickwave_import::recording::{Opened, open, read};

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

type Files = BTreeMap<String, String>;

/// `CLK`, an edge every 10 ticks from tick 5, `D`, every 70 from tick 12, and `V`, a sample every 4,
/// over 10,000 ns; `D` was cut to its first `known`.
fn recording(known: i64) -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let wire = |name: &str, edges: Vec<i64>, end| Channel {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        data: ChannelData::Digital(Digital {
            initial: false,
            end,
            count: edges.len() as u64,
            edges: Box::new(edges.into_iter()),
            gaps: Vec::new(),
        }),
        shaping: Shaping::default(),
    };
    let samples: Vec<f32> = (0..2_500u16).map(f32::from).collect();
    let volts = Channel {
        name: "V".into(),
        source_name: "V".into(),
        source: 0,
        data: ChannelData::Analog(Analog {
            unit: "V".into(),
            first: 0,
            phase: None,
            period: Ratio::integer(4).unwrap(),
            count: 2_500,
            breaks: Vec::new(),
            significant: None,
            samples: Samples::F32(Box::new(samples.into_iter())),
            lost_before: 0,
            lost_after: 0,
        }),
        shaping: Shaping::default(),
    };
    let edges = |from: usize, by: usize, end: i64| (from as i64..end).step_by(by).collect();
    let mut recording = Recording {
        timebase,
        length: 10_000,
        channels: vec![
            wire("CLK", edges(5, 10, 10_000), 10_000),
            wire("D", edges(12, 70, known), known),
            volts,
        ],
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Other("test".into()), timebase)],
    };
    if known < recording.length {
        for channel in &mut recording.channels {
            let to = if channel.name == "D" { known } else { 10_000 };
            channel.shaping.kept = Some(Kept { from: 0, to });
        }
    }
    let mut options = Options::default();
    options.title = Some("Three wires".into());
    options.meta = [("board".into(), "none".into())].into();
    encode(recording, &options).unwrap()
}

/// `file` trimmed to `stretch` as `part.tickwave`, its sidecar `files`.
fn trimmed(
    file: &[u8],
    files: Option<&Files>,
    stretch: Range<i64>,
) -> Result<(Vec<u8>, Trimmed), Error> {
    let input = || {
        let mut input = Input::read(Arc::new(file.to_vec()), "whole")?;
        input.bundled = files.cloned();
        Ok(input)
    };
    let mut out = tempfile::tempfile().unwrap();
    let trimmed = trim(&input, stretch, "part.tickwave", &Quiet, &mut out)?;
    let mut bytes = Vec::new();
    out.seek(SeekFrom::Start(0)).unwrap();
    out.read_to_end(&mut bytes).unwrap();
    let (_, whole) = read(Arc::new(file.to_vec())).unwrap();
    let (header, _) = read(Arc::new(bytes.clone())).unwrap();
    verify(Cursor::new(&bytes), expected(&header, vec![whole]).unwrap()).unwrap();
    Ok((bytes, trimmed))
}

fn opened(file: Vec<u8>) -> Opened {
    open(Arc::new(file)).unwrap()
}

/// The files of a sidecar for the recording `id`: `hand`, which includes the two generators `dec`,
/// with a burst before 1 us and one after, and `quiet`, with nothing after 1 us but a role.
fn sidecar(id: &str, stem: &str, hand: &str, bursts: &[&str], before: &[&str]) -> Files {
    let head = |source: &str, more: &str| {
        format!(
            "{{\"format\":\"tickwave-annotations/1\",\"source\":\"{source}\",\"recording_id\":\"{id}\"{more}}}"
        )
    };
    let lines = |head: String, lines: &[&str]| {
        let all: Vec<&str> = [&*head].into_iter().chain(lines.iter().copied()).collect();
        all.join("\n") + "\n"
    };
    let role = r#","role":[{"label":"probe drives","name":"probe"}]"#;
    Files::from([
        (format!("{stem}.annotations.toml"), hand.replace("ID", id)),
        (format!("{stem}.dec.jsonl"), lines(head("dec", ""), bursts)),
        (
            format!("{stem}.quiet.jsonl"),
            lines(head("quiet", role), before),
        ),
    ])
}

/// Notes, items and views on both sides of 1 us and 3 us, times in ticks and as decimals.
const HAND: &str = r#"# What the file says of itself.
format = "tickwave-annotations/1.3"
recording = "whole.tickwave" # its name
recording_id = "ID"
include = ["whole.dec.jsonl", "whole.quiet.jsonl"]

[view]
channels = ["D", "CLK"]
start = "1 us"
end = 2000

[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = { SWCLK = "CLK", SWDIO = "D" }

[[decode]]
id = "regs"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "wire" } }

[[persistence]]
id = "in-part"
anchor = "CLK:rise"
around = "-2ns..2ns"
span = "0.5us..1.5us"
traces = [{ channel = "D" }]

[[persistence]]
id = "before-it"
anchor = "CLK:rise"
around = "-2ns..2ns"
span = "0us..1us"
traces = [{ channel = "D" }]

[[persistence]]
id = "of-a-note"
anchor = "CLK:rise"
around = "-2ns..2ns"
span = "@over-the-start"
traces = [{ channel = "D" }]

[[persistence]]
id = "of-a-note-that-goes"
anchor = "CLK:rise"
around = "-2ns..2ns"
span = "@before"
traces = [{ channel = "D" }]

[[persistence]]
id = "of-a-programs-note"
anchor = "CLK:rise"
around = "-2ns..2ns"
span = "@dec/burst/1100"
traces = [{ channel = "D" }]

[[persistence]]
id = "of-a-programs-note-that-goes"
anchor = "CLK:rise"
around = "-2ns..2ns"
span = "@dec/burst/100"
traces = [{ channel = "D" }]

# This goes with its note.
[[annotation]]
id = "before"
start = 100
end = 1000

# This stays with its own.
[[annotation]]
id = "over-the-start"
start = 900
end = "1.5 us" # the other form
channels = ["CLK"]
paint = "probe"

[[annotation]]
id = "point"
start = "2000.4 ns"
label = "A point"

[[annotation]]
id = "runs-past"
start = "2.5us"
end = 4000

[[annotation]]
id = "after"
start = 3000

[[annotation]]
id = "item"
ref = "wire/transfer/1000"

[[annotation]]
id = "item-of-an-item"
ref = "regs/access/2999.2"

[[annotation]]
id = "item-after"
ref = "regs/access/3000"

[[annotation]]
id = "generated"
ref = "dec/burst/1100"

[[annotation]]
id = "generated-before"
ref = "dec/burst/100"
"#;

const TRIMMED: &str = r#"# What the file says of itself.
format = "tickwave-annotations/1.3"
recording = "part.tickwave" # its name
recording_id = "ID"
include = ["part.dec.jsonl", "part.quiet.jsonl"]

[view]
channels = ["D", "CLK"]
end = 1000

[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = { SWCLK = "CLK", SWDIO = "D" }

[[decode]]
id = "regs"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "wire" } }

[[persistence]]
id = "in-part"
anchor = "CLK:rise"
around = "-2ns..2ns"
span = "0 s..500 ns"
traces = [{ channel = "D" }]

[[persistence]]
id = "of-a-note"
anchor = "CLK:rise"
around = "-2ns..2ns"
span = "@over-the-start"
traces = [{ channel = "D" }]

[[persistence]]
id = "of-a-programs-note"
anchor = "CLK:rise"
around = "-2ns..2ns"
span = "@dec/burst/1100"
traces = [{ channel = "D" }]

# This stays with its own.
[[annotation]]
id = "over-the-start"
start = 0
end = "500 ns" # the other form
channels = ["CLK"]
paint = "probe"

[[annotation]]
id = "point"
start = "1 us"
label = "A point"

[[annotation]]
id = "runs-past"
start = "1.5 us"
end = 2000

[[annotation]]
id = "item"
ref = "wire/transfer/1000"

[[annotation]]
id = "item-of-an-item"
ref = "regs/access/2999.2"

[[annotation]]
id = "generated"
ref = "dec/burst/1100"
"#;

/// What lies in the stretch comes along, moved to its start and cut at its ends, and every byte of
/// the hand-written file that says nothing of the time stays.
#[test]
fn a_stretch_keeps_its_part_of_the_sidecar() {
    let file = recording(10_000);
    let id = opened(file.clone()).header.content_id.to_string();
    let before = r#"{"channels":["CLK"],"end":200,"id":"burst/100","kind":"burst","start":100}"#;
    let burst = r#"{"channels":["CLK"],"end":1200,"id":"burst/1100","kind":"burst","start":1100}"#;
    let files = sidecar(&id, "whole", HAND, &[before, burst], &[before]);
    let (part, trimmed) = self::trimmed(&file, Some(&files), 1_000..3_000).unwrap();
    assert_eq!(trimmed.notes, []);
    assert_eq!((trimmed.kept, trimmed.outside), (7, 6));

    // In lines that end in CRLF too.
    let mut crlf = files.clone();
    let hand = crlf.get_mut("whole.annotations.toml").unwrap();
    *hand = hand.replace('\n', "\r\n");
    let (same, _) = self::trimmed(&file, Some(&crlf), 1_000..3_000).unwrap();
    let hand = |file: &[u8]| {
        let files = opened(file.to_vec()).bundled.unwrap();
        files["part.annotations.toml"].clone()
    };
    assert_eq!(hand(&same), hand(&part).replace('\n', "\r\n"));

    let part = opened(part);
    let id = part.header.content_id.to_string();
    let moved = r#"{"channels":["CLK"],"end":200,"id":"burst/1100","kind":"burst","start":100}"#;
    let expected = sidecar(&id, "part", TRIMMED, &[moved], &[]);
    let held = part.bundled.unwrap();
    for (name, text) in &expected {
        assert_eq!(held.get(name), Some(text), "{name}");
    }
    assert_eq!(held.len(), expected.len());
    let included: Vec<Included<'_>> = (held.iter())
        .filter(|(name, _)| name.ends_with(".jsonl"))
        .map(|(name, text)| Included { name, text })
        .collect();
    let hand = &held["part.annotations.toml"];
    let checked = annotations::resolve_lenient(hand, &included, &part.header, None);
    assert_eq!(checked.problems, Vec::<String>::new());

    let h = &part.header;
    assert_eq!(h.length, 2_000);
    assert_eq!(h.title.as_deref(), Some("Three wires"));
    assert_eq!(h.meta["board"], "none");
    let ChannelData::Digital(clk) = &part.recording.channels[0].data else {
        panic!("CLK is digital");
    };
    assert_eq!(clk.count, 200);
}

/// The stretch a recording opens on moves with the cut, and ends where that does. One that isn't in
/// it is left out, and said to be; one that goes past both ends is all there is.
#[test]
fn a_stretch_opens_where_the_recording_did() {
    let file = recording(10_000);
    let id = opened(file.clone()).header.content_id.to_string();
    let head = format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n");
    for (view, left, says) in [
        (
            "start = 1500\nend = \"2 us\"",
            "start = 500\nend = \"1 us\"",
            false,
        ),
        ("start = \"2.5us\"\nend = 4000", "start = \"1.5 us\"", false),
        ("start = 1200", "start = 200", false),
        ("end = 1200", "end = 200", false),
        ("start = 500\nend = 9000", "", false),
        ("end = 1000", "", true),
        ("start = 3000", "", true),
        // No reader takes it, so it stays the problem it was.
        (
            "start = 2000\nend = 1000",
            "start = 2000\nend = 1000",
            false,
        ),
    ] {
        let hand = format!("{head}\n[view]\n{view}\n");
        let files = Files::from([("whole.annotations.toml".into(), hand)]);
        let (part, trimmed) = trimmed(&file, Some(&files), 1_000..3_000).unwrap();
        let hand = opened(part).bundled.unwrap()["part.annotations.toml"].clone();
        let held = hand.split_once("\n[view]\n").map_or("", |(_, view)| view);
        assert_eq!(held.trim_end(), left, "{view}");
        let notes: &[Note] = if says { &[Note::OpensWhole] } else { &[] };
        assert_eq!(trimmed.notes, notes, "{view}");
    }
}

/// With no sidecar it bundles none, and one made for another recording stays behind, as a merge
/// leaves it.
#[test]
fn a_stretch_takes_no_sidecar_but_its_own() {
    let file = recording(10_000);
    let (part, trimmed_) = trimmed(&file, None, 0..500).unwrap();
    assert!(opened(part).bundled.is_none() && trimmed_.notes.is_empty());

    let id = format!("blake3:{}", "0".repeat(64));
    let files = sidecar(&id, "whole", HAND, &[], &[]);
    let (part, trimmed) = trimmed(&file, Some(&files), 0..500).unwrap();
    assert!(opened(part).bundled.is_none());
    assert!(matches!(
        &trimmed.notes[..],
        [Note::OtherRecording { whole: true, .. }]
    ));
}

/// A file of generators' annotations alone gets a hand-written one, which a bundle needs.
#[test]
fn a_stretch_of_generated_annotations_alone_names_their_files() {
    let file = recording(10_000);
    let id = opened(file.clone()).header.content_id.to_string();
    let burst = r#"{"channels":["CLK"],"end":1200,"id":"burst/1100","kind":"burst","start":1100}"#;
    let mut files = sidecar(&id, "whole", "", &[burst], &[]);
    files.remove("whole.annotations.toml");
    files.remove("whole.quiet.jsonl");
    let (part, _) = trimmed(&file, Some(&files), 1_000..3_000).unwrap();
    let part = opened(part);
    let id = part.header.content_id;
    assert_eq!(
        part.bundled.unwrap()["part.annotations.toml"],
        format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = [\"part.dec.jsonl\"]\n"
        )
    );
}

/// A channel that a cut before left nothing of in the stretch can't be in a recording of it.
#[test]
fn a_stretch_past_what_a_channel_holds_is_refused() {
    let file = recording(2_000);
    let refused = trimmed(&file, None, 3_000..4_000).err().unwrap();
    assert_eq!(
        refused.to_string(),
        "the recording knows nothing of D in that stretch, so none of it can be kept"
    );
}
