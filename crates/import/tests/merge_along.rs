//! What comes along of the inputs' sidecars into their merge (ANNOTATIONS.md, "Merging"): where each
//! thing goes, what stays behind, and that whatever named a thing still names the same one.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::sync::Arc;

use escapement_tickwave_format::annotations::overlays::OverlayScale;
use escapement_tickwave_format::annotations::persistence::{Anchor, SpanOf};
use escapement_tickwave_format::annotations::{self, Analysis, Annotation, Included, Role};
use escapement_tickwave_format::bundle::bundle;
use escapement_tickwave_format::decode::{Footer, from_memory};
use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Derived, Digital, Ratio, Recording, Samples, Shaping, Source,
    SourceFormat,
};
use escapement_tickwave_import::convert::{Pass, Progress, Step};
use escapement_tickwave_import::merge::{
    Input, InputSettings, Merged, Note, Settings, alongside, merge, merge_with,
};

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

type Files = BTreeMap<String, String>;

/// `CLK`, an edge every 10 ticks from tick 5, `D`, every 70 from tick 12, `V` and `I`, a sample every
/// 4, and `P`, their product, over 10,000 ns.
fn recording() -> Vec<u8> {
    recording_in("A")
}

/// The same, with `I` in `unit`.
fn recording_in(unit: &str) -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let channel = |name: &str, data| Channel {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        data,
        shaping: Shaping::default(),
    };
    let wire = |name: &str, from: usize, by: usize| {
        let edges: Vec<i64> = (from as i64..10_000).step_by(by).collect();
        let data = Digital {
            initial: false,
            end: 10_000,
            count: edges.len() as u64,
            edges: Box::new(edges.into_iter()),
            gaps: Vec::new(),
        };
        channel(name, ChannelData::Digital(data))
    };
    let analog = |name: &str, unit: &str| {
        let data = Analog {
            unit: unit.into(),
            first: 0,
            phase: None,
            period: Ratio::integer(4).unwrap(),
            count: 2_500,
            breaks: Vec::new(),
            significant: None,
            samples: Samples::F32(Box::new((0..2_500u16).map(f32::from))),
            lost_before: 0,
            lost_after: 0,
        };
        channel(name, ChannelData::Analog(data))
    };
    let recording = Recording {
        timebase,
        length: 10_000,
        channels: vec![
            wire("CLK", 5, 10),
            wire("D", 12, 70),
            analog("V", "V"),
            analog("I", unit),
        ],
        derived: vec![Derived::multiply("P", "W", "I", "V")],
        sources: vec![Source::new(SourceFormat::Other("test".into()), timebase)],
    };
    encode(recording, &Options::default()).unwrap()
}

/// One generator's file of a sidecar: its name, its first line's other keys, and its lines.
type Generator<'a> = (&'a str, &'a str, Vec<String>);

/// A sidecar of the recording `id`: `hand`, less what every such file starts with, and `generators`.
fn sidecar(id: &str, hand: &str, generators: &[Generator<'_>]) -> Files {
    let mut files = Files::new();
    for (source, keys, lines) in generators {
        let head = format!(
            r#"{{"format":"tickwave-annotations/1","source":"{source}","recording_id":"{id}"{keys}}}"#
        );
        let text = [&[head], &lines[..]].concat().join("\n") + "\n";
        files.insert(format!("in.{source}.jsonl"), text);
    }
    let include: Vec<&String> = files.keys().collect();
    let head = format!(
        "format = \"tickwave-annotations/1.4\"\nrecording_id = \"{id}\"\ninclude = {include:?}\n"
    );
    files.insert("in.annotations.toml".into(), head + hand);
    files
}

fn header(file: &[u8]) -> Header {
    Footer::parse_file(file).unwrap().header
}

/// Merges `inputs`, each its stem, the sidecar beside it and its recording.
fn run(inputs: &[(&str, Option<Files>, Vec<u8>)], settings: &Settings) -> (Vec<u8>, Merged) {
    let open = || {
        (inputs.iter())
            .map(|(stem, beside, file)| {
                let mut input = Input::read(Arc::new(file.clone()), *stem)?;
                input.beside = beside.clone();
                Ok(input)
            })
            .collect()
    };
    let mut out = Cursor::new(Vec::new());
    let merged = merge(&open, settings, &Quiet, &mut out).unwrap_or_else(|e| panic!("{e}"));
    (out.into_inner(), merged)
}

/// A sidecar as its readers have it.
struct Read {
    annotations: Vec<Annotation>,
    /// The aliases of decoded items: their ids, labels and citations.
    pending: Vec<(String, String, String)>,
    roles: Vec<Role>,
    analyses: Vec<Analysis>,
    overlays: Vec<annotations::Overlay>,
    views: Vec<annotations::Persistence>,
    view: annotations::View,
}

/// `files`, held to every rule against the recording of `header`.
fn read(files: &Files, header: &Header) -> Read {
    let hand = annotations::hand_written(files.keys().map(String::as_str)).unwrap();
    let others = files.iter().filter(|(name, _)| *name != hand);
    let included: Vec<Included<'_>> = others.map(|(name, text)| Included { name, text }).collect();
    let hand = &files[hand];
    let checked = annotations::resolve(hand, &included, header, None)
        .unwrap_or_else(|problems| panic!("{problems:#?}\n{files:#?}"));
    let pending = checked.pending.into_iter();
    Read {
        annotations: checked.annotations,
        pending: pending
            .map(|(_, p)| (p.id, p.label.unwrap_or_default(), p.citation))
            .collect(),
        roles: annotations::roles(hand, &included).0,
        analyses: annotations::analyses(hand, &included, header).0,
        overlays: annotations::overlays(hand, header).0,
        views: annotations::persistences(hand, &included, header).0,
        view: annotations::view(hand, header).unwrap().unwrap_or_default(),
    }
}

/// The sidecar that `out` bundles.
fn bundled(out: &[u8]) -> Files {
    let footer = Footer::parse_file(out).unwrap();
    let sidecar = footer.read_sidecar(from_memory(out)).unwrap();
    sidecar.map(|s| s.files).unwrap_or_default()
}

/// What a merge says of its input `n`'s sidecar.
fn said(merged: &Merged, n: usize) -> Vec<String> {
    let notes = merged.notes.iter();
    let notes = notes.filter(|note| !matches!(note, Note::DerivedLeftOut { .. }));
    (notes.map(Note::to_string))
        .filter(|note| note.starts_with(&format!("input {n}")))
        .collect()
}

/// An input that takes `channels`, each by its own name and the merge's.
fn taking(channels: &[(&str, &str)]) -> InputSettings {
    let renamed = channels.iter();
    InputSettings {
        channels: renamed
            .map(|(own, new)| ((*own).into(), Some((*new).into())))
            .collect(),
        ..InputSettings::default()
    }
}

/// Everything a hand-written file holds of a recording.
const HAND: &str = r##"
[view]
start = "1 us"
channels = ["CLK", "D"]
expected = ["No answer from 0x50"]
expected_kinds = ["line/nak"]
hidden_decoders = ["line"]

# What drives the line.
[[role]]
name = "probe"
weight = 2

[[decode]]
id = "line"
decoder = "uart"
version = 1
inputs = { rx = "D" }
settings = { baud = 9600 }

[[decode]]
id = "frames"
decoder = "smbus"
version = 1

[decode.inputs]
bytes = { analysis = "line" } # not its own

[[overlay]]
label = "supply"
scale = "own"
traces = [{ channel = "V" }, { channel = "I", dash = [2, 1] }]

[[persistence]]
id = "eye"
anchor = "CLK:rise"
around = "-5ns..5ns"
span = "1us..2us"
traces = [
  { channel = "D" }, # what it samples
  { channel = "CLK", anchor = "line/byte" },
]

[[persistence]]
id = "in-the-burst"
anchor = "frames/frame"
around = "-5ns..5ns"
span = "@burst"
scale = "own"
paint = { channel = "D", role = "probe" }
traces = [{ channel = "V" }, { channel = "P" }]

# The first burst.
[[annotation]]
id = "burst"
start = "5 ns" # its first edge
end = 1500
channels = ["CLK", "D"]
measure = { channel = "CLK", what = "rate" }
paint = "probe"

[[annotation]]
id = "reset"
ref = "gen/1"

[[annotation]]
id = "first-byte"
ref = "line/byte/50"
"##;

fn generated() -> Vec<Generator<'static>> {
    let line = r#"{"id":"1","start":7,"end":20,"channels":["D"],"paint":"probe"}"#;
    vec![("gen", "", vec![line.into()])]
}

/// The merged recording's hand-written file.
fn hand(out: &[u8]) -> String {
    bundled(out).remove("merged.annotations.toml").unwrap()
}

/// Its comments and layout come along with each table. Every time is moved with what it marks, 1 us
/// here, and each channel has the merge's name.
#[test]
fn a_hand_written_file_comes_along_on_the_merges_axis_under_its_names() {
    let file = recording();
    let id = header(&file).content_id.to_string();
    let beside = sidecar(&id, HAND, &generated());
    let second = InputSettings {
        align: Some("1us".into()),
        ..taking(&[("CLK", "SCL"), ("D", "SDA"), ("V", "V2"), ("I", "I2")])
    };
    let settings = Settings {
        inputs: vec![taking(&[("CLK", "CLK")]), second],
        ..Settings::default()
    };
    let (out, merged) = run(
        &[("a", None, file.clone()), ("b", Some(beside), file)],
        &settings,
    );
    let came = "input 2 (b): 1 generated annotation, 3 hand-written annotations, 2 decoders, 1 overlay, \
                2 persistence views carried";
    assert_eq!(said(&merged, 2), [came]);
    read(&bundled(&out), &merged.header);
    let id = merged.header.content_id;
    let expect = HAND
        .replace("start = \"1 us\"\nchannels = [\"CLK\", \"D\"]\n", "")
        .replace("\"CLK", "\"SCL")
        .replace("\"D\"", "\"SDA\"")
        .replace("\"V\"", "\"V2\"")
        .replace("\"I\"", "\"I2\"")
        .replace("1us..2us", "2 us..3 us")
        .replace("5 ns\" #", "1.005 us\" #")
        .replace("end = 1500", "end = 2500");
    let head = format!(
        "format = \"tickwave-annotations/1.4\"\nrecording_id = \"{id}\"\ninclude = \
         [\"merged.gen.jsonl\"]\n"
    );
    let hand = hand(&out);
    assert_eq!(hand, head + &expect, "{hand}");
}

/// Before the merge: its notes as it has them, and nothing that takes the channels' data.
#[test]
fn the_notes_alone_are_the_merges() {
    let file = recording();
    let id = header(&file).content_id.to_string();
    let loose = "[[annotation]]\nid = \"all\"\nstart = 9000\n";
    let hand = HAND.to_owned() + loose;
    let beside = Some(sidecar(&id, &hand, &generated()));
    let inputs = [("a", beside.clone(), file.clone()), ("b", beside, file)];
    let settings = Settings {
        inputs: vec![
            taking(&[("CLK", "CLK"), ("D", "D"), ("V", "V"), ("I", "I")]),
            taking(&[("CLK", "SCL"), ("D", "SDA")]),
        ],
        ..Settings::default()
    };
    let (out, merged) = run(&inputs, &settings);
    let whole = read(&bundled(&out), &merged.header);

    let open = |(stem, beside, file): &(&str, Option<Files>, Vec<u8>)| {
        let mut input = Input::read(Arc::new(file.clone()), *stem).unwrap();
        input.beside = beside.clone();
        input
    };
    let mut out = Cursor::new(Vec::new());
    let opened: Vec<Input> = inputs.iter().map(open).collect();
    let before = alongside(&opened, &settings, &Quiet, &mut out).unwrap();
    let alone = read(&bundled(out.get_ref()), &before.header);

    assert_eq!(alone.annotations, whole.annotations);
    assert_eq!(alone.roles, whole.roles);
    assert_eq!(before.header.length, merged.header.length);
    assert_eq!((alone.analyses.len(), alone.pending.len()), (0, 0));
    assert_eq!((alone.overlays.len(), alone.views.len()), (0, 0));
    assert_eq!((whole.analyses.len(), whole.pending.len()), (4, 2));
    assert_eq!(before.notes, merged.notes);
    for merged in [&before, &merged] {
        assert_eq!(merged.loose, [["all"], ["b-all"]]);
    }
}

/// A viewer's preview has a note on no channel on its recording's, to go with those as they're moved.
#[test]
fn a_previews_notes_on_no_channel_are_on_their_recordings() {
    let file = recording();
    let id = header(&file).content_id.to_string();
    let hand = "[[annotation]]\nid = \"all\"\nstart = 9000\n\n\
                [[annotation]]\nid = \"one\"\nstart = 9000\nchannels = [\"D\"]\n";
    let beside = Some(sidecar(&id, hand, &[]));
    let inputs = [("a", beside.clone(), file.clone()), ("b", beside, file)];
    let on = |preview| {
        let settings = Settings {
            inputs: vec![
                taking(&[("CLK", "CLK"), ("D", "D")]),
                taking(&[("CLK", "SCL"), ("D", "SDA")]),
            ],
            preview,
            ..Settings::default()
        };
        let (out, merged) = run(&inputs, &settings);
        let read = read(&bundled(&out), &merged.header);
        let on = read
            .annotations
            .into_iter()
            .map(|a| (a.id, a.channels.join(" ")));
        on.collect::<Vec<_>>()
    };
    let has = |ids: [(&str, &str); 4]| ids.map(|(id, on)| (id.to_owned(), on.to_owned()));
    let one = ("one", "D");
    let other = ("b-one", "SDA");
    assert_eq!(on(false), has([("all", ""), one, ("b-all", ""), other]));
    assert_eq!(
        on(true),
        has([("all", "CLK D"), one, ("b-all", "SCL SDA"), other])
    );
}

/// Whoever merges can change the sidecar once the recording it's for is known, one where nothing came
/// along too.
#[test]
fn a_sidecar_can_be_changed_before_it_is_bundled() {
    let file = recording();
    let id = header(&file).content_id.to_string();
    let hand = "[[annotation]]\nid = \"all\"\nstart = 9000\n";
    let beside = sidecar(&id, hand, &[]);
    for (beside, had) in [(Some(beside), 1), (None, 0)] {
        let open = || {
            let input = |stem: &str| Input::read(Arc::new(file.clone()), stem);
            let (mut a, b) = (input("a")?, input("b")?);
            a.beside = beside.clone();
            Ok(vec![a, b])
        };
        let mut out = Cursor::new(Vec::new());
        let edit = |header: &Header, files: Option<Files>| {
            assert_eq!(files.iter().flatten().count(), had);
            let more = "[[annotation]]\nid = \"more\"\nstart = 1\n";
            let mut own = sidecar(&header.content_id.to_string(), more, &[]);
            Some(own.split_off("in.annotations.toml"))
        };
        let merged = merge_with(&open, &Settings::default(), &Quiet, &mut out, edit).unwrap();
        let out = out.into_inner();
        assert_eq!(header(&out).content_id, merged.header.content_id);
        let ids = read(&bundled(&out), &merged.header).annotations;
        assert_eq!(ids.iter().map(|a| &*a.id).collect::<Vec<_>>(), ["more"]);
    }
}

/// The same sidecar twice: the first's names stay, and the second's take its recording's before them,
/// with all that names them.
#[test]
fn names_two_inputs_give_are_told_apart_with_all_that_names_them() {
    let file = recording();
    let id = header(&file).content_id.to_string();
    let first = sidecar(&id, HAND, &generated());
    let second = sidecar(&id, &HAND.replace("weight = 2", "weight = 3"), &generated());
    let inputs = [
        ("run", Some(first), file.clone()),
        ("Run 2", Some(second), file),
    ];
    let settings = Settings {
        inputs: vec![InputSettings::default(); 2],
        ..Settings::default()
    };
    let (out, merged) = run(&inputs, &settings);
    let read = read(&bundled(&out), &merged.header);
    let ids: Vec<&str> = read.annotations.iter().map(|a| &*a.id).collect();
    assert_eq!(
        ids,
        [
            "burst",
            "reset",
            "Run_2-burst",
            "Run_2-reset",
            "gen/1",
            "Run_2-gen/1"
        ]
    );
    let hand = hand(&out);
    let (_, second) = hand.split_once("id = \"Run_2-line\"").unwrap();
    for line in [
        "bytes = { analysis = \"Run_2-line\" } # not its own",
        "id = \"Run_2-eye\"",
        "  { channel = \"Run 2/CLK\", anchor = \"Run_2-line/byte\" },",
        "anchor = \"Run_2-frames/frame\"",
        "span = \"@Run_2-burst\"",
        "paint = { channel = \"Run 2/D\", role = \"run_2_probe\" }",
        "ref = \"Run_2-gen/1\"",
        "ref = \"Run_2-line/byte/50\"",
    ] {
        assert!(second.lines().any(|l| l == line), "{line}\n{hand}");
    }
    let view = &read.view;
    assert_eq!(view.hidden_decoders, ["line", "Run_2-line"]);
    let kinds: Vec<String> = (view.expected_kinds.iter())
        .map(|(a, k)| format!("{a}/{k}"))
        .collect();
    assert_eq!(kinds, ["line/nak", "Run_2-line/nak"]);
    let renamed = [
        "input 2: generator gen renamed Run_2-gen, since an earlier input's has its name",
        "input 2: 2 decoders renamed, since earlier inputs' have their names: frames is \
         Run_2-frames, line is Run_2-line",
        "input 2: 3 hand-written annotations renamed, since earlier inputs' have their names: burst \
         is Run_2-burst, first-byte is Run_2-first-byte, reset is Run_2-reset",
        "input 2: 2 persistence views renamed, since earlier inputs' have their names: eye is \
         Run_2-eye, in-the-burst is Run_2-in-the-burst",
        "input 2: role probe renamed run_2_probe, since an earlier input declares it differently",
    ];
    assert_eq!(said(&merged, 2)[..5], renamed);
}

/// What names a thing that stays behind stays behind with it, each counted with why.
#[test]
fn what_has_no_place_in_the_merge_stays_behind_and_is_counted() {
    let file = recording();
    let id = header(&file).content_id.to_string();
    let beside = sidecar(&id, HAND, &generated());
    // D stays behind, and with it its decoder, what that names, and the generated note.
    let without_d = "input 2 (b): 1 generated annotation left out: none of their channels is taken";
    for (channels, came, left) in [
        (
            &[("CLK", "SCL"), ("V", "V2")][..],
            &["1 hand-written annotation"][..],
            &[
                without_d,
                "input 2 (b): 2 decoders left out: what they read isn't all taken",
                "input 2 (b): 2 hand-written annotations left out: what they name doesn't come along",
                "input 2 (b): 1 overlay left out: fewer than two channels are left for them",
                "input 2 (b): 1 persistence view left out: none of their channels is taken",
                "input 2 (b): 1 persistence view left out: what they're taken around doesn't come along",
            ][..],
        ),
        (
            &[("D", "D")],
            &[
                "1 generated annotation",
                "3 hand-written annotations",
                "2 decoders",
            ],
            &[
                "input 2 (b): 1 overlay left out: fewer than two channels are left for them",
                "input 2 (b): 1 persistence view left out: what they're taken around doesn't come along",
                "input 2 (b): 1 persistence view left out: none of their channels is taken",
            ],
        ),
    ] {
        let inputs = [
            ("a", None, file.clone()),
            ("b", Some(beside.clone()), file.clone()),
        ];
        let settings = Settings {
            inputs: vec![taking(&[("CLK", "CLK")]), taking(channels)],
            ..Settings::default()
        };
        let (out, merged) = run(&inputs, &settings);
        read(&bundled(&out), &merged.header);
        let came = format!("input 2 (b): {} carried", came.join(", "));
        let mut said = said(&merged, 2);
        assert_eq!(said.remove(0), came);
        said.sort_unstable();
        let mut left = left.to_vec();
        left.sort_unstable();
        assert_eq!(said, left);
    }
}

/// Opening a recording shows the sidecar beside it, or the one it bundles where a reader refuses that,
/// and a merge carries the same one.
#[test]
fn the_sidecar_beside_an_input_comes_before_the_one_it_bundles() {
    let file = recording();
    let id = header(&file).content_id.to_string();
    let noted = |id: &str, name: &str| {
        let note = format!("\n[[annotation]]\nid = \"{name}\"\nstart = 1\n");
        sidecar(id, &note, &[])
    };
    let footer = Footer::parse_file(&file).unwrap();
    let holding = bundle(&file, &footer, noted(&id, "inside"), 3).unwrap();
    let other = format!("blake3:{}", "7".repeat(64));
    let not_toml = Files::from([("in.annotations.toml".to_owned(), "not TOML".to_owned())]);
    let stale = format!(
        "input 1 (a): its sidecar is left out: in.annotations.toml was made for {other}, but the \
         recording is {id}"
    );
    let unread = "input 1 (a): its sidecar's in.annotations.toml does not read, and is left out";
    for (beside, came, why) in [
        (None, "inside", None),
        (Some(noted(&id, "beside")), "beside", None),
        (Some(noted(&other, "beside")), "inside", Some(&*stale)),
        (Some(not_toml), "inside", Some(unread)),
    ] {
        let inputs = [("a", beside, holding.clone()), ("b", None, file.clone())];
        let (out, merged) = run(&inputs, &Settings::default());
        let read = read(&bundled(&out), &merged.header);
        let ids: Vec<&str> = read.annotations.iter().map(|a| &*a.id).collect();
        assert_eq!(ids, [came]);
        let mut said = said(&merged, 1);
        let carried = "input 1 (a): 1 hand-written annotation carried";
        assert_eq!(said.pop().as_deref(), Some(carried));
        assert_eq!(said, Vec::from_iter(why));
    }
    // What generators wrote doesn't hang on a hand-written file that doesn't read.
    let mut files = sidecar(&id, "", &generated());
    files.insert("in.annotations.toml".into(), "not TOML".into());
    let inputs = [("a", Some(files), file.clone()), ("b", None, file)];
    let (_, merged) = run(&inputs, &Settings::default());
    let carried = "input 1 (a): 1 generated annotation carried";
    assert_eq!(said(&merged, 1), [unread, carried]);
}

/// With channels left out or named anew, a table says no more than is so of those it has left.
#[test]
fn a_table_says_no_more_than_its_channels_let_it() {
    let file = recording_in("V");
    let id = header(&file).content_id.to_string();
    let hand = r#"
[[overlay]]
label = "apart"
scale = "shared"
traces = [{ channel = "V" }, { channel = "I" }]

[[persistence]]
id = "sampled"
anchor = "D:rise"
around = "0ns..5ns"
scale = "own"
traces = [{ channel = "V" }, { channel = "P" }]

[[annotation]]
id = "on-d-now"
start = 5
end = 500
channels = ["CLK", "D"]
measure = { channel = "CLK", what = "rate" }

[[annotation]]
id = "on-none-now"
start = 5
end = 500
channels = ["CLK"]
measure = { channel = "D", what = "rate" }
"#;
    let merged = |named: &[(&str, &str)], units: Vec<(String, String)>| {
        let settings = Settings {
            inputs: vec![taking(&[("CLK", "CLK")]), taking(named)],
            units,
            ..Settings::default()
        };
        let inputs = [
            ("a", None, file.clone()),
            ("b", Some(sidecar(&id, hand, &[])), file.clone()),
        ];
        let (out, merged) = run(&inputs, &settings);
        let read = read(&bundled(&out), &merged.header);
        (read, said(&merged, 2).split_off(1))
    };
    // As text, `#D:rise` is an anchor on a kind of annotation.
    let named = [("D", "#D"), ("V", "V2"), ("I", "I2")];
    let (read, left) = merged(&named, vec![("I2".into(), "mV".into())]);
    assert_eq!(read.overlays[0].scale, OverlayScale::Own);
    let [note] = &read.annotations[..] else {
        panic!("{:?}", read.annotations)
    };
    assert_eq!((&*note.id, &note.measure), ("on-d-now", &None));
    assert_eq!(note.channels, ["#D"]);
    let gone = [
        "input 2 (b): 1 hand-written annotation left out: none of their channels is taken",
        "input 2 (b): 1 persistence view left out: what they're taken around doesn't come along",
    ];
    assert_eq!(left, gone);
    // P goes with I, and one trace with values takes no scale.
    let (read, _) = merged(&[("D", "SDA"), ("V", "V2")], Vec::new());
    let [view] = &read.views[..] else {
        panic!("{:?}", read.views)
    };
    let traces: Vec<&str> = view.traces.iter().map(|t| &*t.channel).collect();
    assert_eq!((traces, view.scale), (vec!["V2"], None));
}

/// Decoded items paint by the decoder's own names, so a view of them keeps the role's, though the
/// input's own declaration of it has another now. Without a decoder, only that can be meant.
#[test]
fn a_views_role_that_only_a_decoder_paints_with_keeps_its_name() {
    let file = recording();
    let id = header(&file).content_id.to_string();
    let hand = |weight: usize, decode: &str| {
        format!(
            "\n[[role]]\nname = \"x\"\nweight = {weight}\n{decode}\n[[persistence]]\nid = \"v\"\n\
             anchor = \"CLK:rise\"\naround = \"0ns..5ns\"\npaint = {{ channel = \"D\", role = \"x\" }}\n\
             traces = [{{ channel = \"D\" }}]\n"
        )
    };
    let decode =
        "\n[[decode]]\nid = \"d\"\ndecoder = \"uart\"\nversion = 1\ninputs = { rx = \"D\" }\n";
    for (decode, role) in [(decode, "x"), ("", "b_x")] {
        let of = |stem, weight| {
            let files = sidecar(&id, &hand(weight, decode), &[]);
            (stem, Some(files), file.clone())
        };
        let (out, merged) = run(&[of("a", 1), of("b", 2)], &Settings::default());
        let read = read(&bundled(&out), &merged.header);
        let paint = read.views[1].paint.as_ref().unwrap();
        assert_eq!(paint.role, role, "{decode}");
    }
}

/// A persistence view around each annotation of a kind would take in another input's, and an error is
/// news again where an input whose decoders may give it doesn't expect it.
#[test]
fn what_would_be_false_of_the_inputs_together_stays_behind() {
    let file = recording();
    let id = header(&file).content_id.to_string();
    let decoder =
        "\n[[decode]]\nid = \"d\"\ndecoder = \"uart\"\nversion = 1\ninputs = { rx = \"D\" }\n";
    let around = |kind: &str| {
        format!(
            "\n[[persistence]]\nid = \"{kind}\"\nanchor = \"#{kind}\"\naround = \"0ns..5ns\"\n\
             traces = [{{ channel = \"D\" }}]\n"
        )
    };
    let of_kind =
        |kind: &str| format!("\n[[annotation]]\nid = \"n\"\nstart = 1\nkind = \"{kind}\"\n");
    let expects = |texts: &str| format!("\n[view]\nexpected = [{texts}]\n");
    // Its own kind alone, one of the other's, and one of a decoded item the other names.
    let first = [
        &*expects("\"both\", \"one\""),
        decoder,
        &around("own"),
        &around("other's"),
        &around("byte"),
        &of_kind("own"),
    ];
    let named = "\n[[annotation]]\nid = \"b\"\nref = \"d/byte/9\"\n";
    let second = [&*expects("\"both\""), decoder, &of_kind("other's"), named];
    let inputs = |second: &str| {
        [
            ("a", Some(sidecar(&id, &first.concat(), &[])), file.clone()),
            ("b", Some(sidecar(&id, second, &[])), file.clone()),
        ]
    };
    let (out, merged) = run(&inputs(&second.concat()), &Settings::default());
    let both = read(&bundled(&out), &merged.header);
    let ids: Vec<&str> = both.views.iter().map(|v| &*v.id).collect();
    assert_eq!(
        (ids, both.view.expected),
        (vec!["own"], vec!["both".into()])
    );
    let said = said(&merged, 1);
    let left = [
        "input 1 (a): 2 persistence views left out: they're taken around a kind of annotation that \
         another input has too",
        "input 1 (a): 1 expected error left out: another input's decoders don't expect them",
    ];
    assert_eq!(said[1..], left);
    // One with no decoder gives no error, so what it expects isn't asked.
    let (out, merged) = run(&inputs(&of_kind("other")), &Settings::default());
    let alone = read(&bundled(&out), &merged.header);
    assert_eq!((alone.views.len(), alone.view.expected.len()), (3, 2));
}

/// What a file of a later minor version holds comes along as it is, but for a table no merge knows, and
/// the merged file names that version.
#[test]
fn what_this_version_doesnt_know_comes_along_named() {
    let file = recording();
    let id = header(&file).content_id.to_string();
    let own = "glow = 3\n\n[[annotation]]\nid = \"a\"\nstart = 1\nshade = 2\n";
    let mut later = sidecar(&id, own, &[]);
    let text = later.get_mut("in.annotations.toml").unwrap();
    *text = text.replace("/1.4", "/1.9");
    let inputs = [("a", None, file.clone()), ("b", Some(later), file)];
    let (out, merged) = run(&inputs, &Settings::default());
    let hand = hand(&out);
    assert!(
        hand.starts_with("format = \"tickwave-annotations/1.9\"\n"),
        "{hand}"
    );
    assert!(
        hand.contains("shade = 2\n") && !hand.contains("glow"),
        "{hand}"
    );
    assert_eq!(
        said(&merged, 2)[0],
        "input 2 (b): the TOML file: \"tickwave-annotations/1.9\" is newer than this reader, which \
         leaves out annotation.shade, glow. The merge carries it as it is, but for glow"
    );
}

/// A sidecar holds 64 of each table, and `--overlay`'s own rows come before the inputs'.
#[test]
fn tables_past_the_most_a_sidecar_holds_stay_behind() {
    let file = recording();
    let id = header(&file).content_id.to_string();
    let hand = |n: usize| {
        let table = |k| {
            let rx = if k < 4 { "CLK" } else { "D" };
            format!(
                "\n[[decode]]\nid = \"d{k}\"\ndecoder = \"uart\"\nversion = 1\ninputs = {{ rx = \"{rx}\" }}\n\
                 \n[[persistence]]\nid = \"p{k}\"\nanchor = \"D:rise\"\naround = \"0ns..5ns\"\n\
                 traces = [{{ channel = \"D\" }}]\n"
            )
        };
        let supply =
            "\n[[overlay]]\nscale = \"own\"\ntraces = [{ channel = \"V\" }, { channel = \"P\" }]\n";
        (0..n).map(table).collect::<String>() + supply
    };
    let of = |stem, n| (stem, Some(sidecar(&id, &hand(n), &[])), file.clone());
    let inputs = [of("a", 40), of("b", 30)];
    // Four of its decoders read the channel that b leaves out, which take no room.
    let taken = taking(&[("D", "b/D"), ("V", "b/V"), ("I", "b/I")]);
    let settings = Settings {
        inputs: vec![InputSettings::default(), taken],
        overlay: true,
        ..Settings::default()
    };
    let (_, merged) = run(&inputs, &settings);
    let files = Files::from_iter(merged.sidecar.clone().unwrap());
    let read = read(&files, &merged.header);
    assert_eq!((read.analyses.len(), read.views.len()), (64, 64));
    let rows = read.overlays.iter().map(|o| o.label.as_deref());
    assert_eq!(rows.collect::<Vec<_>>(), [Some("V"), Some("I"), Some("P")]);
    let left = [
        "input 2 (b): 4 decoders left out: what they read isn't all taken",
        "input 2 (b): 2 decoders left out: a sidecar holds 64 at most",
        "input 2 (b): 1 overlay left out: fewer than two channels are left for them",
        "input 2 (b): 6 persistence views left out: a sidecar holds 64 at most",
    ];
    let said = said(&merged, 2);
    assert_eq!(said[said.len() - 4..], left);
}

/// Names that random inputs give their things: a few, and what renaming one of them would give.
const NAMES: [&str; 8] = [
    "x", "y", "two-x", "two-y", "two-2-x", "two-3-x", "two_x", "two_2_x",
];
const STEMS: [&str; 3] = ["one", "two", "two"];
const CHANNELS: [&str; 4] = ["CLK", "D", "V", "I"];

/// Up to `most` of `of`, in any order.
fn some<T: Copy>(rng: &mut fastrand::Rng, of: &[T], most: usize) -> Vec<T> {
    let mut of = of.to_vec();
    rng.shuffle(&mut of);
    of.truncate(rng.usize(0..=most));
    of
}

/// A sidecar that checks, for input `n`. Each thing that can has a label of its own, by which it is
/// found again in the merge, and names others of its own at random.
fn random(rng: &mut fastrand::Rng, id: &str, n: usize) -> Files {
    let mut hand = String::new();
    let roles = some(rng, &["x", "two_x", "two_2_x"], 3);
    let mut declared = [String::new(), String::new()];
    for role in &roles {
        // One in two is declared as another input's may be.
        let weight = if rng.bool() { n } else { 3 };
        match rng.bool() {
            true => declared[0] += &format!("\n[[role]]\nname = \"{role}\"\nweight = {weight}\n"),
            false => declared[1] += &format!(r#"{{"name":"{role}","weight":{weight}}},"#),
        }
    }
    let sources = some(rng, &NAMES, 5);
    let (generators, decoders) = sources.split_at(sources.len() / 2);
    let role = |rng: &mut fastrand::Rng| rng.choice(&roles).copied().filter(|_| rng.bool());
    let mut generated = Vec::new();
    for (at, source) in generators.iter().enumerate() {
        let lines = (0..rng.usize(0..3)).map(|k| {
            let paint = role(rng).map_or(String::new(), |r| format!(r#","paint":"{r}""#));
            let channels = some(rng, &CHANNELS, 2);
            format!(
                r#"{{"id":"{k}","start":{},"label":"{n} {source} {k}","channels":{channels:?}{paint}}}"#,
                rng.i64(0..10_000)
            )
        });
        let lines = lines.collect();
        let keys = match declared[1].trim_end_matches(',') {
            declared if at == 0 && !declared.is_empty() => format!(r#","role":[{declared}]"#),
            _ => String::new(),
        };
        generated.push((*source, keys, lines));
    }
    if generators.is_empty() {
        let list = declared[1].split_terminator("},").map(|role| {
            let (name, weight) = role.split_once(r#"","weight":"#).unwrap();
            let name = name.trim_start_matches(r#"{"name":""#);
            format!("\n[[role]]\nname = \"{name}\"\nweight = {weight}\n")
        });
        declared[0] += &list.collect::<String>();
    }
    hand += &declared[0];
    for (at, decoder) in decoders.iter().enumerate() {
        let input = match at > 0 && rng.bool() {
            true => format!("{{ analysis = \"{}\" }}", decoders[rng.usize(0..at)]),
            false => format!("\"{}\"", CHANNELS[rng.usize(0..2)]),
        };
        hand += &format!(
            "\n[[decode]]\nid = \"{decoder}\"\ndecoder = \"uart\"\nversion = 1\nlabel = \"{n} \
             {decoder}\"\ninputs = {{ rx = {input} }}\n"
        );
    }
    let mut targets: Vec<String> = Vec::new();
    for (source, _, lines) in &generated {
        let lines: &Vec<String> = lines;
        targets.extend((0..lines.len()).map(|k| format!("{source}/{k}")));
    }
    targets.extend(
        decoders
            .iter()
            .map(|d| format!("{d}/byte/{}", rng.i64(0..10_000))),
    );
    let notes = some(rng, &NAMES, 6);
    for note in &notes {
        let at = match rng.choice(&targets).filter(|_| rng.bool()) {
            Some(target) => format!("ref = \"{target}\""),
            None => {
                let channels = some(rng, &CHANNELS, 2);
                format!("start = {}\nchannels = {channels:?}", rng.i64(0..10_000))
            }
        };
        let paint = role(rng).map_or(String::new(), |r| format!("paint = \"{r}\"\n"));
        hand +=
            &format!("\n[[annotation]]\nid = \"{note}\"\nlabel = \"{n} {note}\"\n{at}\n{paint}");
    }
    targets.retain(|t| t.matches('/').count() == 1);
    targets.extend(notes.iter().map(|note| (*note).to_owned()));
    for view in some(rng, &NAMES, 4) {
        let mut anchor = || match rng.choice(decoders).filter(|_| rng.bool()) {
            Some(decoder) => format!("{decoder}/byte"),
            None => format!("{}:rise", CHANNELS[rng.usize(0..2)]),
        };
        let (own, traced) = (anchor(), anchor());
        let span = rng.choice(&targets).filter(|_| rng.bool());
        let span = span.map_or(String::new(), |t| format!("span = \"@{t}\"\n"));
        let paint = role(rng).map_or(String::new(), |r| {
            let channel = CHANNELS[rng.usize(0..4)];
            format!("paint = {{ channel = \"{channel}\", role = \"{r}\" }}\n")
        });
        hand += &format!(
            "\n[[persistence]]\nid = \"{view}\"\nlabel = \"{n} {view}\"\nanchor = \"{own}\"\naround = \
             \"0ns..9ns\"\n{span}{paint}scale = \"own\"\ntraces = [{{ channel = \"V\", anchor = \
             \"{traced}\" }}, {{ channel = \"I\" }}]\n"
        );
    }
    let hidden = decoders.iter().filter(|_| rng.bool());
    let hidden: Vec<&str> = hidden.copied().collect();
    if !hidden.is_empty() {
        let kinds: Vec<String> = hidden.iter().map(|d| format!("{d}/nak")).collect();
        hand += &format!("\n[view]\nhidden_decoders = {hidden:?}\nexpected_kinds = {kinds:?}\n");
    }
    let generated: Vec<Generator<'_>> = (generated.iter())
        .map(|(source, keys, lines)| (*source, &**keys, lines.clone()))
        .collect();
    sidecar(id, &hand, &generated)
}

/// What the things of a sidecar name, each by the label of what it names, so whatever each is called.
/// A channel is by its own name, which the merge puts its input's number before. A view's role that
/// only a decoder can paint with keeps the decoder's name for it, so it's named only where `every`.
fn meant(read: &Read, every: bool) -> BTreeMap<String, BTreeSet<String>> {
    let channel = |name: &str| name.rsplit(' ').next().unwrap().to_owned();
    let decoder = |id: &str| {
        let a = read.analyses.iter().find(|a| a.id == id);
        a.unwrap_or_else(|| panic!("no decoder {id}"))
            .label
            .clone()
            .unwrap()
    };
    // Declared alike, but for its name.
    let role = |name: &str| {
        let role = read.roles.iter().find(|r| r.name == name).unwrap();
        format!("{} at {}", role.label, role.weight)
    };
    let cited = |citation: &str| {
        let (id, rest) = citation.split_once('/').unwrap();
        format!("{} {rest}", decoder(id))
    };
    let labelled = |id: &str| {
        let note = read.annotations.iter().find(|a| a.id == id);
        let alias = read.pending.iter().find(|(own, ..)| own == id);
        let label = note.map(|a| a.label.clone().unwrap());
        label
            .or_else(|| Some(alias?.1.clone()))
            .unwrap_or_else(|| panic!("no note {id}"))
    };
    let anchor = |anchor: &Anchor| match anchor {
        Anchor::Edge { channel: of, .. } => channel(of),
        Anchor::Decoded { analysis, kind } => format!("{} {kind}", decoder(analysis)),
        _ => unreachable!("none is around a kind"),
    };
    let mut all = BTreeMap::new();
    let mut add = |what: &str, label: &str, names: Vec<Option<String>>| {
        let names = names.into_iter().flatten().collect();
        let first = all.insert(format!("{what} {label}"), names);
        assert_eq!(first, None, "{what} {label} is there twice");
    };
    for a in &read.annotations {
        let target = a.target.as_deref().map(labelled);
        let channels = a.channels.iter().map(|c| Some(channel(c)));
        let mut names = vec![target, a.paint.as_deref().map(role)];
        // An alias's are its target's, which on no channel is named on every one.
        names.extend(channels.filter(|_| a.source.is_none() && a.target.is_none()));
        add("note", a.label.as_deref().unwrap(), names);
    }
    for (_, label, citation) in &read.pending {
        add("note", label, vec![Some(cited(citation))]);
    }
    for a in &read.analyses {
        let input = match &a.inputs["rx"] {
            annotations::Input::Channel(name) => channel(name),
            annotations::Input::Analysis { analysis } => decoder(analysis),
        };
        add("decoder", a.label.as_deref().unwrap(), vec![Some(input)]);
    }
    for v in &read.views {
        let span = v.span.as_ref().map(|span| match span {
            SpanOf::Annotation { id } => labelled(id),
            _ => unreachable!("none gives times"),
        });
        let mut names = vec![Some(anchor(&v.anchor)), span];
        names.extend(v.paint.iter().map(|p| Some(channel(&p.channel))));
        let input = &v.label.as_deref().unwrap()[..2];
        let its = |label: &Option<String>| label.as_ref().is_some_and(|l| l.starts_with(input));
        let paints = |role: &str| {
            let mut notes = read.annotations.iter().filter(|a| its(&a.label));
            every
                || notes.any(|a| a.paint.as_deref() == Some(role))
                || !read.analyses.iter().any(|a| its(&a.label))
        };
        let painted = v.paint.iter().filter(|p| paints(&p.role));
        names.extend(painted.map(|p| Some(role(&p.role))));
        names.extend(v.traces.iter().map(|t| Some(channel(&t.channel))));
        names.extend(v.traces.iter().map(|t| t.anchor.as_ref().map(anchor)));
        add("view", v.label.as_deref().unwrap(), names);
    }
    let hidden = read.view.hidden_decoders.iter().map(|id| Some(decoder(id)));
    add("view's", "hidden", hidden.collect());
    let kinds = read.view.expected_kinds.iter();
    let kinds = kinds.map(|(id, kind)| Some(format!("{} {kind}", decoder(id))));
    add("view's", "expected", kinds.collect());
    all
}

/// `sidecars` merged, input `n`'s taking `channels[n]`, each given its input's number before its name.
fn merged_of(sidecars: Vec<Option<Files>>, files: &[Vec<u8>], channels: &[Vec<&str>]) -> Vec<u8> {
    let inputs = channels.iter().enumerate().map(|(n, taken)| {
        let named = taken
            .iter()
            .map(|c| ((*c).to_owned(), Some(format!("{n} {c}"))));
        InputSettings {
            channels: named.collect(),
            ..InputSettings::default()
        }
    });
    let settings = Settings {
        inputs: inputs.collect(),
        ..Settings::default()
    };
    let inputs = STEMS.iter().zip(sidecars).zip(files);
    let inputs = inputs.map(|((stem, sidecar), file)| (*stem, sidecar, file.clone()));
    run(&inputs.collect::<Vec<_>>(), &settings).0
}

/// Three inputs whose things have each other's names, and the names that those would be given: the
/// merge checks, holds each thing once, and each names what it named in its own input. A first
/// input's names stay. Beside its recording or bundled in it, a sidecar gives the same merge. Where
/// channels are left out, a thing names no other than it did.
#[test]
fn whatever_names_a_thing_in_an_input_names_it_in_the_merge() {
    let file = recording();
    let own = header(&file);
    let id = own.content_id.to_string();
    let footer = Footer::parse_file(&file).unwrap();
    let plain = vec![file.clone(); STEMS.len()];
    let ids = |read: &Read| -> Vec<String> {
        let notes = read.annotations.iter().map(|a| &a.id);
        let notes = notes.chain(read.pending.iter().map(|p| &p.0));
        let decoders = read.analyses.iter().map(|a| &a.id);
        let views = read.views.iter().map(|v| &v.id);
        notes.chain(decoders).chain(views).cloned().collect()
    };
    let (mut named, mut cut) = (0, 0);
    for seed in 0..40 {
        let mut rng = fastrand::Rng::with_seed(seed);
        let sidecars: Vec<Files> = (0..STEMS.len()).map(|n| random(&mut rng, &id, n)).collect();
        let expected = |every| {
            let mut all: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for (thing, names) in sidecars.iter().flat_map(|s| meant(&read(s, &own), every)) {
                all.entry(thing).or_default().extend(names);
            }
            all
        };
        let beside = || sidecars.iter().cloned().map(Some).collect::<Vec<_>>();
        let every = vec![CHANNELS.to_vec(); STEMS.len()];
        let out = merged_of(beside(), &plain, &every);
        let files = bundled(&out);
        let got = read(&files, &header(&out));
        let context = || format!("seed {seed}: {sidecars:#?} gave {files:#?}");
        assert_eq!(meant(&got, false), expected(false), "{}", context());
        let all = ids(&got);
        let first = ids(&read(&sidecars[0], &own));
        assert!(first.iter().all(|id| all.contains(id)), "{}", context());
        named += expected(false).values().map(BTreeSet::len).sum::<usize>();

        let inside = |s: &Files| bundle(&file, &footer, s.clone(), 3).unwrap();
        let inside: Vec<_> = sidecars.iter().map(inside).collect();
        let inside = merged_of(vec![None; STEMS.len()], &inside, &every);
        assert_eq!(bundled(&inside), files, "seed {seed}: beside and bundled");

        let mut taken = || {
            let mut taken = some(&mut rng, &CHANNELS, 3);
            taken.extend(taken.is_empty().then_some("D"));
            taken
        };
        let taken: Vec<_> = (0..STEMS.len()).map(|_| taken()).collect();
        let out = merged_of(beside(), &plain, &taken);
        let files = bundled(&out);
        let expected = expected(true);
        cut += expected.len();
        for (thing, names) in meant(&read(&files, &header(&out)), false) {
            let own = &expected[&thing];
            assert!(
                names.is_subset(own),
                "seed {seed}: {thing} names {names:?}, not of {own:?}: {sidecars:#?} on \
                 {taken:?} gave {files:#?}"
            );
            cut -= 1;
        }
    }
    assert!(
        named > 500 && cut > 100,
        "{named} names, {cut} things left out"
    );
}
