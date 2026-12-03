//! Decoding in a sidecar (ANNOTATIONS.md, "Decoding" and "Decoded items"): the hand-written file's
//! `[[decode]]` tables held to their rules, a `ref` that cites a decoded item, which waits for a
//! decode rather than being a problem, and how such an alias joins its item.

use std::collections::BTreeMap;

use escapement_tickwave_format::annotations::{
    Analysis, Citation, Included, Input, Item, Measure, MeasureKind, Pending, analyses,
    analyses_json, joined_label, joined_values, notes, recipe, resolve, resolve_apart,
    resolve_apart_json, resolve_json, resolve_lenient,
};
use escapement_tickwave_format::header::{
    ChannelHeader, ChannelKind, Header, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use serde_json::json;

const ID: &str = "blake3:00ff000000000000000000000000000000000000000000000000000000000000";

/// A recording of 1 s at 1 ns a tick: SWCLK and SWDIO.
fn header() -> Header {
    let digital = |name: &str| ChannelHeader {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data: ChannelKind::Digital {
            initial: true,
            end: 1_000_000_000,
            edges: 10,
            gaps: Vec::new(),
            gap_count: None,
        },
        shaping: Default::default(),
        overview_shift: None,
        blocks: 1,
        overview_blocks: Vec::new(),
        codec: None,
        requires: Vec::new(),
    };
    Header {
        timebase: Ratio::integer(1_000_000_000).unwrap(),
        length: 1_000_000_000,
        channels: vec![digital("SWCLK"), digital("SWDIO")],
        derived: Vec::new(),
        sources: vec![SourceHeader::new(
            SourceFormat::Vcd,
            Ratio::integer(1_000_000_000).unwrap(),
        )],
        title: None,
        meta: Default::default(),
        content_id: ID.parse().unwrap(),
        overview_shift: 12,
        annotation_parts: None,
        auxiliary: None,
        requires: Vec::new(),
    }
}

/// A hand-written file of `format`'s minor version, including `rec.wire_swd.jsonl`, with `body`.
fn hand(minor: &str, body: &str) -> String {
    format!(
        "format = \"tickwave-annotations/1{minor}\"\nrecording_id = \"{ID}\"\n\
         include = [\"rec.wire_swd.jsonl\"]\n\n{body}"
    )
}

const GENERATED: &str = r#"{"format": "tickwave-annotations/1", "source": "wire_swd", "recording_id": "blake3:00ff000000000000000000000000000000000000000000000000000000000000"}
{"id": "misread/412093311", "kind": "misread", "start": 412093311, "end": 412094105, "channels": ["SWDIO"], "label": "parity wrong"}
"#;

fn included(text: &str) -> Vec<Included<'_>> {
    vec![Included {
        name: "rec.wire_swd.jsonl",
        text,
    }]
}

/// ANNOTATIONS.md's `[[decode]]` example: SWD on two channels, and two analyses stacked on it.
const DECODE: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
settings = { pause = "20 ms" }
"#;

/// The tables and the problems `body`, after a 1.1 head, gives, from its TOML and from the JSON
/// a page makes of it, which must agree.
fn tables(body: &str) -> (Vec<Analysis>, Vec<String>) {
    let text = hand(".1", body);
    let got = analyses(&text, &included(GENERATED), &header());
    let json = serde_json::to_string(&toml::from_str::<toml::Value>(&text).unwrap()).unwrap();
    assert_eq!(
        analyses_json(&json, &included(GENERATED), &header()),
        got,
        "from JSON"
    );
    got
}

fn ids(analyses: &[Analysis]) -> Vec<&str> {
    analyses.iter().map(|a| a.id.as_str()).collect()
}

fn assert_problem(found: &[String], needle: &str) {
    assert!(
        found.iter().any(|p| p.contains(needle)),
        "no problem mentions {needle:?}: {found:#?}"
    );
}

#[test]
fn decode_tables_read_as_the_file_gives_them() {
    let (got, problems) = tables(DECODE);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(
        got[0],
        Analysis {
            id: "swd".into(),
            decoder: "swd".into(),
            version: 1,
            label: Some("SWD".into()),
            inputs: BTreeMap::from([
                ("SWCLK".into(), Input::Channel("SWCLK".into())),
                ("SWDIO".into(), Input::Channel("SWDIO".into())),
            ]),
            settings: serde_json::Map::new(),
        }
    );
    assert_eq!(
        got[2].inputs,
        BTreeMap::from([(
            "transfers".into(),
            Input::Analysis {
                analysis: "swd".into()
            }
        )])
    );
    assert_eq!(got[2].label, None);
    assert_eq!(
        got[2].settings,
        serde_json::Map::from_iter([("pause".into(), json!("20 ms"))])
    );
    // In JSON as the file gives it, an input a channel's name or `{"analysis": id}`.
    assert_eq!(
        serde_json::to_value(&got[2]).unwrap(),
        json!({"id": "sessions", "decoder": "swd-sessions", "version": 1, "label": null,
               "inputs": {"transfers": {"analysis": "swd"}}, "settings": {"pause": "20 ms"}})
    );
    // A setting is the decoder's to check: any value reads.
    let (got, problems) = tables(
        "[[decode]]\nid = \"x\"\ndecoder = \"d\"\nversion = 0\ninputs = {}\n\
         settings = { a = 1, b = true, c = [1, 2], d = { e = \"f\" } }\n",
    );
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(
        serde_json::to_value(&got[0].settings).unwrap(),
        json!({"a": 1, "b": true, "c": [1, 2], "d": {"e": "f"}})
    );
    // The resolver checks them as the entry point does.
    resolve(&hand(".1", DECODE), &included(GENERATED), &header(), None).unwrap();
}

/// A recipe file is `[[decode]]` tables and nothing else, each held to a sidecar's rules, with
/// every problem. It names no recording, so a channel of any name reads.
#[test]
fn a_recipe_is_decode_tables_held_to_a_sidecars_rules() {
    let table = |id: &str, inputs: &str| {
        format!("[[decode]]\nid = \"{id}\"\ndecoder = \"d\"\nversion = 1\ninputs = {inputs}\n")
    };
    let swd = table("swd", "{ SWCLK = \"C9\" }");
    let upon = table("adi", "{ transfers = { analysis = \"swd\" } }");
    let got = recipe(&format!("{swd}{upon}settings = {{ pause = \"20 ms\" }}\n")).unwrap();
    assert_eq!(ids(&got), ["swd", "adi"]);
    assert_eq!(got[0].inputs["SWCLK"], Input::Channel("C9".into()));
    assert_eq!(got[1].settings["pause"], json!("20 ms"));
    assert_eq!(recipe(""), Ok(vec![]));
    let refused = |text: &str| recipe(text).unwrap_err();
    assert_eq!(
        refused(&format!("format = \"tickwave-annotations/1.1\"\n{swd}")),
        ["the recipe holds [[decode]] tables and nothing else, not format"]
    );
    assert_eq!(
        refused("[decode]\nid = \"a\"\n"),
        ["the recipe: decode is an array of tables, [[decode]]"]
    );
    assert!(
        refused("[[decode]")[0].starts_with("the recipe: "),
        "not TOML"
    );
    let no_inputs = "[[decode]]\nid = \"x\"\ndecoder = \"d\"\nversion = 1\n";
    assert_eq!(
        refused(&format!("{no_inputs}{swd}{swd}")),
        [
            "decode \"x\": has no inputs",
            "decode \"swd\": id is used twice"
        ],
        "every problem"
    );
}

/// Each field's rule broken once, in a table of its own between two that hold: a problem naming
/// the table, which is left out, and the other two kept.
#[test]
fn a_decode_table_holds_to_its_fields() {
    let good =
        "[[decode]]\nid = \"a\"\ndecoder = \"d\"\nversion = 1\ninputs = { SWCLK = \"SWCLK\" }\n";
    let last = good.replace("\"a\"", "\"z\"");
    for (table, says) in [
        (
            "decoder = \"d\"\nversion = 1\ninputs = {}",
            "decode 2: has no id",
        ),
        (
            "id = 3\ndecoder = \"d\"\nversion = 1\ninputs = {}",
            "decode 2: id is not text",
        ),
        (
            "id = \"\"\ndecoder = \"d\"\nversion = 1\ninputs = {}",
            "decode 2: id \"\": an empty id",
        ),
        (
            "id = \"s w\"\ndecoder = \"d\"\nversion = 1\ninputs = {}",
            "decode 2: id \"s w\": an id holds no whitespace, '/' or '\\'",
        ),
        (
            "id = \"s/w\"\ndecoder = \"d\"\nversion = 1\ninputs = {}",
            "decode 2: id \"s/w\": an id holds no whitespace",
        ),
        (
            "id = 's\\w'\ndecoder = \"d\"\nversion = 1\ninputs = {}",
            "decode 2: id \"s\\\\w\": an id holds no whitespace",
        ),
        (
            "id = \"b\"\nversion = 1\ninputs = {}",
            "decode \"b\": has no decoder",
        ),
        (
            "id = \"b\"\ndecoder = 1\nversion = 1\ninputs = {}",
            "decode \"b\": decoder is not text",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\ninputs = {}",
            "decode \"b\": has no version",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = -1\ninputs = {}",
            "decode \"b\": version is the decoder's major version, a whole number from 0 to 4294967295",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = 4294967296\ninputs = {}",
            "decode \"b\": version is the decoder's major version",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = 1.0\ninputs = {}",
            "decode \"b\": version is the decoder's major version",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = \"1\"\ninputs = {}",
            "decode \"b\": version is the decoder's major version",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = 1",
            "decode \"b\": has no inputs",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = 1\ninputs = \"SWCLK\"",
            "decode \"b\": inputs is a table",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = 1\ninputs = { clock = 3 }",
            "decode \"b\": input \"clock\" is a channel's name or { analysis = \"<id>\" }",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = 1\ninputs = { up = { analysis = 3 } }",
            "decode \"b\": input \"up\" is a channel's name",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = 1\ninputs = { up = { analysis = \"a\", by = 1 } }",
            "decode \"b\": input \"up\" is a channel's name",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = 1\ninputs = { up = { channel = \"SWCLK\" } }",
            "decode \"b\": input \"up\" is a channel's name",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = 1\ninputs = { up = {} }",
            "decode \"b\": input \"up\" is a channel's name",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = 1\ninputs = {}\nlabel = 2",
            "decode \"b\": label is not text",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = 1\ninputs = {}\nsettings = [1]",
            "decode \"b\": settings is a table",
        ),
        (
            "id = \"b\"\ndecoder = \"d\"\nversion = 1\ninputs = {}\nchannels = [\"SWCLK\"]",
            "decode \"b\": unknown field \"channels\"; a [[decode]] table takes id, decoder, version, \
             label, inputs and settings",
        ),
    ] {
        let body = format!("{good}\n[[decode]]\n{table}\n\n{last}");
        let (got, problems) = tables(&body);
        assert_eq!(ids(&got), ["a", "z"], "{table}");
        assert_problem(&problems, says);
        assert_eq!(problems.len(), 1, "{table}: {problems:#?}");
    }
    // A table that isn't one.
    let (got, problems) = tables("decode = [3]\n");
    assert!(got.is_empty());
    assert_eq!(problems, ["decode 1 is not a table"]);
}

#[test]
fn a_file_holds_at_most_64_decode_tables() {
    let table = |n: usize| {
        format!("[[decode]]\nid = \"a{n}\"\ndecoder = \"d\"\nversion = 1\ninputs = {{}}\n\n")
    };
    let at_most: String = (0..64).map(table).collect();
    let (got, problems) = tables(&at_most);
    assert_eq!((got.len(), problems.len()), (64, 0));
    let past = at_most + &table(64);
    let (got, problems) = tables(&past);
    assert_eq!(got.len(), 64);
    assert_eq!(ids(&got).last(), Some(&"a63"));
    assert_eq!(
        problems,
        ["the TOML file holds 65 [[decode]] tables, more than 64"]
    );
}

/// An id names one analysis: not another table's, nor a generator's, so a citation's first segment
/// says which it names.
#[test]
fn an_analysis_id_is_unique_among_analyses_and_generators() {
    let (got, problems) = tables(&format!(
        "{DECODE}\n[[decode]]\nid = \"swd\"\ndecoder = \"other\"\nversion = 2\ninputs = {{}}\n"
    ));
    assert_eq!(ids(&got), ["swd", "adi", "sessions"]);
    assert_eq!(got[0].decoder, "swd", "the first of an id is kept");
    assert_eq!(problems, ["decode \"swd\": id is used twice"]);
    let (got, problems) =
        tables("[[decode]]\nid = \"wire_swd\"\ndecoder = \"swd\"\nversion = 1\ninputs = {}\n");
    assert!(got.is_empty());
    assert_eq!(
        problems,
        ["decode \"wire_swd\": a generator in the sidecar has this name"]
    );
}

#[test]
fn every_channel_a_table_names_exists() {
    let (got, problems) = tables(&DECODE.replace("SWDIO = \"SWDIO\"", "SWDIO = \"TMS\""));
    assert!(got.is_empty(), "swd, and the two that read it");
    assert_eq!(
        problems,
        [
            "decode \"swd\": input \"SWDIO\": no channel \"TMS\"",
            "decode \"adi\": reads \"swd\", which is left out",
            "decode \"sessions\": reads \"swd\", which is left out",
        ]
    );
}

#[test]
fn every_analysis_a_table_reads_is_another_table() {
    let (got, problems) = tables(&DECODE.replace(
        "transfers = { analysis = \"swd\" } }\nsettings",
        "transfers = { analysis = \"jtag\" } }\nsettings",
    ));
    assert_eq!(ids(&got), ["swd", "adi"]);
    assert_eq!(
        problems,
        ["decode \"sessions\": input \"transfers\": no [[decode]] table is \"jtag\""]
    );
}

#[test]
fn the_analyses_read_each_other_in_no_cycle() {
    let reads = |id: &str, up: &str| {
        format!(
            "[[decode]]\nid = \"{id}\"\ndecoder = \"d\"\nversion = 1\n\
             inputs = {{ up = {{ analysis = \"{up}\" }} }}\n\n"
        )
    };
    let body = [
        reads("a", "b"),
        reads("b", "c"),
        reads("c", "a"),
        reads("d", "a"),
        reads("e", "e"),
    ]
    .concat()
        + "[[decode]]\nid = \"f\"\ndecoder = \"d\"\nversion = 1\ninputs = { SWCLK = \"SWCLK\" }\n";
    let (got, problems) = tables(&body);
    assert_eq!(ids(&got), ["f"]);
    assert_eq!(
        problems,
        [
            "decode \"a\": the analyses read each other in a cycle, a reads b reads c reads a",
            "decode \"b\": the analyses read each other in a cycle, b reads c reads a reads b",
            "decode \"c\": the analyses read each other in a cycle, c reads a reads b reads c",
            "decode \"d\": reads \"a\", which is left out",
            "decode \"e\": the analyses read each other in a cycle, e reads e",
        ]
    );
}

/// A table left out leaves out every table that reads it, near or far, and says why: a reader
/// shows the rest.
#[test]
fn a_table_left_out_leaves_out_what_reads_it() {
    let body = DECODE.replace("version = 1\nlabel = \"SWD\"", "label = \"SWD\"")
        + "\n[[decode]]\nid = \"mem\"\ndecoder = \"mem-ap\"\nversion = 1\n\
           inputs = { accesses = { analysis = \"adi\" } }\n";
    let (got, problems) = tables(&body);
    assert!(got.is_empty());
    assert_eq!(
        problems,
        [
            "decode \"swd\": has no version",
            "decode \"adi\": reads \"swd\", which is left out",
            "decode \"sessions\": reads \"swd\", which is left out",
            "decode \"mem\": reads \"adi\", which is left out",
        ]
    );
    let text = hand(".1", &body);
    let found = resolve(&text, &included(GENERATED), &header(), None).unwrap_err();
    assert_eq!(found, problems);
    // A lenient reader keeps the annotations, and names the same.
    let read = resolve_lenient(&text, &included(GENERATED), &header(), None);
    assert_eq!(read.annotations.len(), 1);
    assert_eq!(read.problems, problems);
}

/// A file of minor version 0 holds no `[[decode]]` table: one is a problem, and is not read. The
/// rest of the file reads.
#[test]
fn decode_in_a_file_of_minor_version_0_is_a_problem() {
    let says = "the TOML file: [[decode]] needs format \"tickwave-annotations/1.1\"";
    let text = hand("", DECODE);
    assert_eq!(
        analyses(&text, &included(GENERATED), &header()),
        (Vec::new(), vec![says.to_owned()])
    );
    assert_eq!(
        resolve(&text, &included(GENERATED), &header(), None).unwrap_err(),
        [says]
    );
    let read = resolve_lenient(&text, &included(GENERATED), &header(), None);
    assert_eq!(read.annotations.len(), 1);
    assert_eq!(read.problems, [says]);
    // And no note: this reader knows the table.
    assert!(notes(&text, &included(GENERATED)).is_empty());
}

/// ANNOTATIONS.md, "Versions": a later minor version may add a `[[decode]]` table's fields, which
/// this reader leaves out and notes. At its own version each is a problem.
#[test]
fn a_later_minor_versions_decode_field_is_left_out_and_noted() {
    let later = DECODE.replace("label = \"SWD\"", "label = \"SWD\"\nwindow = \"100 us\"");
    let text = hand(".2", &later);
    let (got, problems) = analyses(&text, &included(GENERATED), &header());
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(got, tables(DECODE).0);
    assert_eq!(
        notes(&text, &included(GENERATED)),
        [
            "the TOML file: \"tickwave-annotations/1.2\" is newer than this reader, which leaves out \
             decode.window"
        ]
    );
    resolve(&text, &included(GENERATED), &header(), None).unwrap();
    // At this reader's own version, the field is a problem, and the table and what reads it are
    // left out.
    let (got, problems) = tables(&later);
    assert!(got.is_empty());
    assert_eq!(
        problems,
        [
            "decode \"swd\": unknown field \"window\"; a [[decode]] table takes id, decoder, \
             version, label, inputs and settings",
            "decode \"adi\": reads \"swd\", which is left out",
            "decode \"sessions\": reads \"swd\", which is left out",
        ]
    );
}

/// ANNOTATIONS.md's alias of a decoded item, between two hand-written annotations.
const ALIAS: &str = r#"
[[annotation]]
id = "before"
start = 1000
end = 2000

[[annotation]]
id = "session-50"
ref = "sessions/session/377858886"
label = "50 MHz asked"
values = { asked = "50 MHz" }

[[annotation]]
id = "after"
ref = "wire_swd/misread/412093311"
"#;

fn session_50() -> Pending {
    Pending {
        id: "session-50".into(),
        citation: "sessions/session/377858886".into(),
        label: Some("50 MHz asked".into()),
        kind: None,
        text: None,
        paint: None,
        values: Some(BTreeMap::from([("asked".into(), "50 MHz".into())])),
    }
}

fn ids_of(list: &[escapement_tickwave_format::annotations::Annotation]) -> Vec<&str> {
    list.iter().map(|a| a.id.as_str()).collect()
}

/// An alias of a decoded item can't resolve without a decode: every entry point that returns
/// annotations returns it as pending, with its own fields and its citation, at its place in
/// sidecar order, and not as a problem.
#[test]
fn an_alias_of_a_decoded_item_waits_for_a_decode() {
    let text = hand(".1", &format!("{DECODE}{ALIAS}"));
    let inc = included(GENERATED);
    let got = resolve(&text, &inc, &header(), None).unwrap();
    assert_eq!(
        ids_of(&got.annotations),
        ["before", "after", "wire_swd/misread/412093311"]
    );
    // Second in sidecar order: index 1 once it is put in.
    assert_eq!(got.pending, [(1, session_50())]);
    let json = serde_json::to_string(&toml::from_str::<toml::Value>(&text).unwrap()).unwrap();
    assert_eq!(resolve_json(&json, &inc, &header(), None).unwrap(), got);
    let lenient = resolve_lenient(&text, &inc, &header(), None);
    assert_eq!(lenient.problems, Vec::<String>::new());
    assert_eq!(
        (&lenient.annotations, &lenient.pending),
        (&got.annotations, &got.pending)
    );
    // Apart, as a bundle's generator files come, each its first line alone: its place is in the
    // hand-written file, as the annotations' are.
    let heads = included(GENERATED.lines().next().unwrap());
    let none = |_: &str| None;
    let apart = resolve_apart(&text, &heads, &header(), &none);
    assert_eq!(apart.pending, [(1, session_50())]);
    let places: Vec<usize> = apart.annotations.iter().map(|(p, _)| *p).collect();
    assert_eq!(
        places,
        [0],
        "the alias of a generated one has no target here"
    );
    assert_eq!(resolve_apart_json(&json, &heads, &header(), &none), apart);
    // In JSON, its fields and its citation as `ref`.
    assert_eq!(
        serde_json::to_value(&got.pending[0].1).unwrap(),
        json!({"id": "session-50", "ref": "sessions/session/377858886", "label": "50 MHz asked",
               "kind": null, "text": null, "paint": null, "values": {"asked": "50 MHz"}})
    );
}

/// Where a lenient reader leaves out an annotation before the alias, the alias's index counts the
/// annotations kept, so putting it in keeps sidecar order.
#[test]
fn a_pending_alias_takes_its_place_among_the_annotations_kept() {
    let body = format!("{DECODE}{ALIAS}").replace("start = 1000", "start = \"1 minute\"");
    let read = resolve_lenient(&hand(".1", &body), &included(GENERATED), &header(), None);
    assert_problem(&read.problems, "annotation 1: start:");
    assert_eq!(
        ids_of(&read.annotations),
        ["after", "wire_swd/misread/412093311"]
    );
    assert_eq!(read.pending, [(0, session_50())]);
    // Apart, its place stays its place in the file, as the annotations' do.
    let heads = included(GENERATED.lines().next().unwrap());
    let apart = resolve_apart(&hand(".1", &body), &heads, &header(), &|_| None);
    assert!(apart.annotations.is_empty());
    assert_eq!(apart.pending, [(1, session_50())]);
    // Two in a row: each index counts the one put in before it.
    let body = format!(
        "{DECODE}{ALIAS}\n[[annotation]]\nid = \"session-51\"\nref = \"sessions/session/377900000\"\n"
    )
    .replace(
        "[[annotation]]\nid = \"after\"",
        "[[annotation]]\nid = \"session-49\"\nref = \"swd/transfer/377000000\"\n\n[[annotation]]\nid = \"after\"",
    );
    let got = resolve(&hand(".1", &body), &included(GENERATED), &header(), None).unwrap();
    let pending: Vec<(usize, &str)> = got
        .pending
        .iter()
        .map(|(at, a)| (*at, a.id.as_str()))
        .collect();
    assert_eq!(
        pending,
        [(1, "session-50"), (2, "session-49"), (4, "session-51")]
    );
    let mut all: Vec<&str> = ids_of(&got.annotations);
    for (at, id) in pending {
        all.insert(at, id);
    }
    assert_eq!(
        all,
        [
            "before",
            "session-50",
            "session-49",
            "after",
            "session-51",
            "wire_swd/misread/412093311"
        ]
    );
}

/// A file of minor version 0 keeps version 1.0's rule: a `ref` names a generated annotation, so
/// one shaped as a citation of an analysis it declares, which it may not, does not resolve.
#[test]
fn a_ref_in_a_file_of_minor_version_0_names_a_generated_annotation() {
    let text = hand("", &format!("{DECODE}{ALIAS}"));
    let found = resolve(&text, &included(GENERATED), &header(), None).unwrap_err();
    assert_eq!(
        found,
        [
            "the TOML file: [[decode]] needs format \"tickwave-annotations/1.1\"",
            "annotation 2: ref \"sessions/session/377858886\" does not resolve"
        ]
    );
    let read = resolve_lenient(&text, &included(GENERATED), &header(), None);
    assert!(read.pending.is_empty());
}

/// A citation has the shape `<analysis>/<kind>/<anchor>[.<discriminator>]`, as the decode
/// crate's `citation` writes it: its anchor a tick on the analysis's timeline in digits, its
/// discriminator a whole number from 1. Any other is a problem. Its first segment, an analysis the
/// file declares, makes it one.
#[test]
fn a_citation_has_a_decoded_items_shape() {
    for good in [
        "sessions/session/0",
        "sessions/session/9007199254740991",
        "sessions/session/-9007199254740991",
        "sessions/session/-40",
        "sessions/request/412093311.3",
        "sessions/tap/412093311.10",
        "sessions/session/1.5",
    ] {
        let body = format!(
            "{DECODE}{}",
            ALIAS.replace("sessions/session/377858886", good)
        );
        let got = resolve(&hand(".1", &body), &included(GENERATED), &header(), None)
            .unwrap_or_else(|e| panic!("{good}: {e:?}"));
        assert_eq!(got.pending[0].1.citation, good);
    }
    for (bad, says) in [
        ("sessions", "its shape"),
        ("sessions/session", "its shape"),
        ("sessions/session/377858886/1", "its shape"),
        ("sessions/session/", "its anchor \"\" is not a tick"),
        ("sessions//377858886", "its kind is empty"),
        ("sessions/a b/1", "its kind holds whitespace"),
        (
            "sessions/session/377858886.",
            "its discriminator \"\" is not a whole number",
        ),
        (
            "sessions/session/377858886.0",
            "its discriminator \"0\" is not a whole number",
        ),
        (
            "sessions/session/377858886.01",
            "its discriminator \"01\" is not a whole number",
        ),
        (
            "sessions/session/377858886.a",
            "its discriminator \"a\" is not a whole number",
        ),
        (
            "sessions/session/377858886.-1",
            "its discriminator \"-1\" is not a whole number",
        ),
        (
            "sessions/session/377858886.1.2",
            "its discriminator \"1.2\" is not a whole number",
        ),
        (
            "sessions/session/0377858886",
            "its anchor \"0377858886\" is not a tick",
        ),
        ("sessions/session/-0", "its anchor \"-0\" is not a tick"),
        ("sessions/session/--1", "its anchor \"--1\" is not a tick"),
        ("sessions/session/+1", "its anchor \"+1\" is not a tick"),
        ("sessions/session/1e3", "its anchor \"1e3\" is not a tick"),
        ("sessions/session/ 1", "its anchor \" 1\" is not a tick"),
        (
            "sessions/session/9007199254740992",
            "its anchor 9007199254740992 is not within 2^53 of 0",
        ),
        (
            "sessions/session/-9007199254740992",
            "its anchor -9007199254740992 is not within 2^53",
        ),
        (
            "sessions/session/99999999999999999999",
            "is not within 2^53 of 0",
        ),
    ] {
        let body = format!(
            "{DECODE}{}",
            ALIAS.replace("sessions/session/377858886", bad)
        );
        let found =
            resolve(&hand(".1", &body), &included(GENERATED), &header(), None).expect_err(bad);
        let says = if says == "its shape" {
            "a decoded item's citation is <analysis>/<kind>/<anchor>, with .<discriminator> after \
             it where the decoder gives one"
        } else {
            says
        };
        assert_problem(&found, says);
        assert!(
            found[0].starts_with(&format!("annotation 2: ref {bad:?}")),
            "{found:?}"
        );
    }
    // The parts, read.
    assert_eq!(
        Citation::parse("swd/transfer/412093311.2"),
        Ok(Citation {
            analysis: "swd",
            kind: "transfer",
            anchor: 412_093_311,
            discriminator: Some("2"),
        })
    );
    assert_eq!(
        Citation::parse("swd/transfer/-40").map(|c| (c.anchor, c.discriminator)),
        Ok((-40, None))
    );
    // Its discriminator as an id holds it: 0 where it gives none, and none past 2^32 - 1.
    let disc = |c: &str| Citation::parse(c).unwrap().disc();
    assert_eq!(disc("swd/transfer/40"), Ok(0));
    assert_eq!(disc("swd/transfer/40.4294967295"), Ok(u32::MAX));
    assert_eq!(
        disc("swd/transfer/40.4294967296"),
        Err("its discriminator isn't one swd gives".into())
    );
}

/// In a 1.1 file, a `ref` whose first segment is no analysis is a generated annotation's id, and
/// the problem says it is neither.
#[test]
fn a_ref_that_names_neither_says_so() {
    let body = format!(
        "{DECODE}{}",
        ALIAS.replace("sessions/session", "session/session")
    );
    let found = resolve(&hand(".1", &body), &included(GENERATED), &header(), None).unwrap_err();
    assert_eq!(
        found,
        [
            "annotation 2: ref \"session/session/377858886\" does not resolve: no generated \
             annotation has this id, and no [[decode]] table is \"session\""
        ]
    );
}

/// An alias takes its item's span, channels and measure: one that gives its own is a problem,
/// as a start or an end on any alias is.
#[test]
fn an_alias_of_a_decoded_item_gives_no_span_channels_or_measure() {
    for (field, says) in [
        (
            "channels = [\"SWDIO\"]",
            "an alias of a decoded item takes the item's channels; drop channels",
        ),
        (
            "measure = { channel = \"SWCLK\", what = \"rate\" }",
            "an alias of a decoded item takes the measure the item's kind declares; drop measure",
        ),
        (
            "start = 5",
            "a ref takes its span from its target; drop start and end",
        ),
        (
            "end = 5",
            "a ref takes its span from its target; drop start and end",
        ),
    ] {
        let body = format!("{DECODE}{ALIAS}").replace(
            "label = \"50 MHz asked\"",
            &format!("label = \"50 MHz asked\"\n{field}"),
        );
        let found = resolve(&hand(".1", &body), &included(GENERATED), &header(), None).unwrap_err();
        assert_eq!(found, [format!("annotation 2: {says}")], "{field}");
        // A lenient reader leaves the alias out.
        let read = resolve_lenient(&hand(".1", &body), &included(GENERATED), &header(), None);
        assert!(read.pending.is_empty());
    }
    // Its own id, paint and values are held to the rules any annotation's are.
    let body = format!("{DECODE}{ALIAS}").replace("asked = \"50 MHz\"", "asked = \"50MHz\"");
    let found = resolve(&hand(".1", &body), &included(GENERATED), &header(), None).unwrap_err();
    assert_problem(
        &found,
        "annotation 2: values: asked = \"50MHz\" is not a decimal",
    );
}

/// A lenient reader keeps an alias only of an analysis it keeps, and says why it leaves one out.
#[test]
fn an_alias_of_an_analysis_left_out_is_left_out() {
    let body = format!("{DECODE}{ALIAS}").replace(
        "transfers = { analysis = \"swd\" } }\nsettings",
        "transfers = { analysis = \"swd\" } }\ncolour = 1\nsettings",
    );
    let read = resolve_lenient(&hand(".1", &body), &included(GENERATED), &header(), None);
    assert!(read.pending.is_empty());
    assert_eq!(
        read.problems,
        [
            "decode \"sessions\": unknown field \"colour\"; a [[decode]] table takes id, decoder, \
             version, label, inputs and settings",
            "annotation 2: ref \"sessions/session/377858886\" cites an item of analysis \
             \"sessions\", which is left out",
        ]
    );
    assert_eq!(ids_of(&read.annotations).len(), 3);
}

/// ANNOTATIONS.md, "Decoded items": the alias's label comes first, then the item's, as one label.
#[test]
fn an_alias_label_comes_before_its_items() {
    let item = "17,095 transfers, 17,010 OK, 85 WAIT; read data 37.5 MHz, write data 49.9 MHz";
    assert_eq!(
        joined_label(Some("50 MHz asked"), Some(item)).as_deref(),
        Some(
            "50 MHz asked: 17,095 transfers, 17,010 OK, 85 WAIT; read data 37.5 MHz, write data \
             49.9 MHz"
        )
    );
    assert_eq!(joined_label(Some("ours"), None).as_deref(), Some("ours"));
    assert_eq!(joined_label(None, Some(item)).as_deref(), Some(item));
    assert_eq!(joined_label(None, None), None);
    // An empty label, on either side, counts as none: no colon is left hanging.
    assert_eq!(joined_label(Some(""), Some(item)).as_deref(), Some(item));
    assert_eq!(
        joined_label(Some("ours"), Some("")).as_deref(),
        Some("ours")
    );
    assert_eq!(joined_label(Some(""), None), None);
    assert_eq!(joined_label(None, Some("")), None);
    assert_eq!(joined_label(Some(""), Some("")), None);
}

/// An alias's values add names the item doesn't have; one it has is a problem, so a file can't
/// restate a figure from the wire.
#[test]
fn an_alias_adds_values_and_restates_none() {
    let map = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    };
    let item = map(&[("read_data", "37.5 MHz"), ("write_data", "49.9 MHz")]);
    let alias = map(&[("asked", "50 MHz")]);
    assert_eq!(
        joined_values(Some(&alias), Some(&item)),
        Ok(Some(map(&[
            ("asked", "50 MHz"),
            ("read_data", "37.5 MHz"),
            ("write_data", "49.9 MHz")
        ])))
    );
    assert_eq!(joined_values(Some(&alias), None), Ok(Some(alias.clone())));
    assert_eq!(joined_values(None, Some(&item)), Ok(Some(item.clone())));
    assert_eq!(joined_values(None, None), Ok(None));
    // The same figure restated is a problem too, not only a different one.
    let restating = map(&[
        ("asked", "50 MHz"),
        ("read_data", "40 MHz"),
        ("write_data", "49.9 MHz"),
    ]);
    assert_eq!(
        joined_values(Some(&restating), Some(&item)),
        Err(vec![
            "values: read_data is the item's own; an alias of a decoded item adds values, and \
             restates none"
                .to_owned(),
            "values: write_data is the item's own; an alias of a decoded item adds values, and \
             restates none"
                .to_owned(),
        ])
    );
}

/// Resolved with its item, an alias takes the item's span, channels and measure, joins the labels
/// and values, and keeps its own kind, text and paint, its kind the citation's where it gives none.
#[test]
fn an_alias_resolves_with_its_item() {
    let item = Item {
        start: 377_858_886,
        end: Some(378_400_000),
        channels: vec!["SWCLK".into(), "SWDIO".into()],
        label: Some("17,095 transfers".into()),
        measure: Some(Measure {
            channel: "SWCLK".into(),
            what: MeasureKind::Rate,
        }),
        values: Some(BTreeMap::from([("read_data".into(), "37.5 MHz".into())])),
    };
    let a = session_50().resolve(item.clone()).unwrap();
    assert_eq!(a.id, "session-50");
    assert_eq!(
        (a.source, a.target.as_deref()),
        (None, Some("sessions/session/377858886"))
    );
    assert_eq!((a.start, a.end), (377_858_886, Some(378_400_000)));
    assert_eq!(a.channels, ["SWCLK", "SWDIO"]);
    assert_eq!(a.measure, item.measure);
    assert_eq!(a.label.as_deref(), Some("50 MHz asked: 17,095 transfers"));
    assert_eq!(
        a.values,
        Some(BTreeMap::from([
            ("asked".into(), "50 MHz".into()),
            ("read_data".into(), "37.5 MHz".into())
        ]))
    );
    assert_eq!(a.kind.as_deref(), Some("session"));
    assert_eq!((a.text, a.paint), (None, None));
    let own = Pending {
        kind: Some("evidence".into()),
        text: Some("Longer.".into()),
        paint: Some("probe".into()),
        ..session_50()
    };
    let a = own.resolve(item.clone()).unwrap();
    assert_eq!(
        (a.kind.as_deref(), a.text.as_deref(), a.paint.as_deref()),
        (Some("evidence"), Some("Longer."), Some("probe"))
    );
    let restating = Pending {
        values: Some(BTreeMap::from([("read_data".into(), "40 MHz".into())])),
        ..session_50()
    };
    assert_eq!(
        restating.resolve(item).unwrap_err(),
        [
            "values: read_data is the item's own; an alias of a decoded item adds values, and \
             restates none"
        ]
    );
}

/// A table that takes a generator's name is a problem, and is left out; the generator's name still
/// names its annotations, so a lenient reader keeps each alias of one.
#[test]
fn a_table_named_as_a_generator_leaves_the_generators_aliases_alone() {
    let body = format!(
        "{DECODE}\n[[decode]]\nid = \"wire_swd\"\ndecoder = \"swd\"\nversion = 1\ninputs = {{}}\n{ALIAS}"
    );
    let text = hand(".1", &body);
    let found = resolve(&text, &included(GENERATED), &header(), None).unwrap_err();
    assert_eq!(
        found,
        ["decode \"wire_swd\": a generator in the sidecar has this name"]
    );
    let read = resolve_lenient(&text, &included(GENERATED), &header(), None);
    assert_eq!(read.problems, found);
    let after = read.annotations.iter().find(|a| a.id == "after").unwrap();
    assert_eq!(after.target.as_deref(), Some("wire_swd/misread/412093311"));
    assert_eq!(read.pending, [(1, session_50())]);
}
