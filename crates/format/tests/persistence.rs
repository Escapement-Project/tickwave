//! Persistence views (ANNOTATIONS.md, "Persistence"): the hand-written file's `[[persistence]]`
//! tables, held to the recording and the sidecar; each broken rule a problem the check names, its
//! table left out and the rest kept; and the versions that may hold them. The grammar of an
//! anchor, a window and a span is held to testdata/view/persistence.json in the crate's own tests.

use escapement_tickwave_format::annotations::persistence::{Anchor, Edge, SpanOf};
use escapement_tickwave_format::annotations::{
    Colour, Included, OverlayScale, PaintFilter, Persistence, notes, persistences,
    persistences_json, resolve, resolve_apart, resolve_lenient,
};
use escapement_tickwave_format::header::{ChannelKind, Header};

mod common;

const ID: &str = "blake3:00ff000000000000000000000000000000000000000000000000000000000000";

/// 1 ms at 1 ns a tick: TCKC, TMSC and run1/CLK, digital; V1 to V3 in volts and I in amps,
/// analog; and P, I × V1 in watts.
fn header() -> Header {
    let mut h = common::header(1_000_000, ["TCKC", "TMSC"], ID);
    let mut clk = h.channels[0].clone();
    clk.name = "run1/CLK".into();
    h.channels.push(clk);
    for (name, unit) in [("V1", "V"), ("V2", "V"), ("V3", "V"), ("I", "A")] {
        h = common::with_analog(h, name, unit);
    }
    let p =
        serde_json::json!({"name": "P", "unit": "W", "op": "multiply", "operands": ["I", "V1"]});
    h.derived.push(serde_json::from_value(p).unwrap());
    h
}

/// A hand-written file of `minor`, declaring role `probe` and holding annotation `first`, with
/// `tables` after.
fn hand(minor: &str, tables: &str) -> String {
    format!(
        "format = \"tickwave-annotations/1{minor}\"\nrecording_id = \"{ID}\"\n\n\
         [[role]]\nname = \"probe\"\n\n\
         [[annotation]]\nid = \"first\"\nstart = \"100 ns\"\nend = \"900 ns\"\n\
         channels = [\"TCKC\"]\n{tables}"
    )
}

/// A `[[decode]]` table of SWD on TCKC and TMSC, id `wire`.
const WIRE: &str = "\n[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
                    inputs = { SWCLK = \"TCKC\", SWDIO = \"TMSC\" }\n";

/// Every field: an edge anchor, a span in ticks, a paint filter, a shared scale over two analog
/// traces, and a digital trace with an anchor of its own.
const EYE: &str = "\n[[persistence]]\nid = \"eye\"\nlabel = \"The eye\"\nanchor = \"TCKC:rise\"\n\
    around = \"-20ns..80ns\"\nspan = \"100ns..900ns\"\npaint = { channel = \"TMSC\", role = \"probe\" }\n\
    scale = \"shared\"\ntraces = [{ channel = \"V1\", series = \"verge\" }, \
    { channel = \"V2\", colour = [\"#D9480F\", \"#ff8a50\"], dash = [2, 1] }, \
    { channel = \"TMSC\", anchor = \"TCKC:fall\" }]\n";
/// The fewest fields: a kind's anchor, a window and one digital trace.
const WRITES: &str = "\n[[persistence]]\nid = \"writes\"\nanchor = \"#write\"\naround = \"0s..1us\"\n\
     traces = [{ channel = \"TCKC\" }]\n";
/// A decoded item's anchor, over the span of annotation `first`.
const TRANSFERS: &str = "\n[[persistence]]\nid = \"transfers\"\nanchor = \"wire/transfer\"\n\
    around = \"-1us..1us\"\nspan = \"@first\"\ntraces = [{ channel = \"TMSC\" }]\n";

const NONE: &[Included<'_>] = &[];

/// The tables `tables` give in a 1.3 file with `WIRE`, and every problem.
fn read(tables: &str) -> (Vec<Persistence>, Vec<String>) {
    persistences(&hand(".3", &format!("{WIRE}{tables}")), NONE, &header())
}

/// The problems `resolve` gives for `tables` in a 1.3 file with `WIRE`, none where it passes.
fn checked(tables: &str) -> Vec<String> {
    resolve(
        &hand(".3", &format!("{WIRE}{tables}")),
        NONE,
        &header(),
        None,
    )
    .err()
    .unwrap_or_default()
}

#[test]
fn a_table_reads_each_field_in_order() {
    let (got, problems) = read(&format!("{EYE}{WRITES}{TRANSFERS}"));
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(got.len(), 3);
    let eye = &got[0];
    assert_eq!(eye.id, "eye");
    assert_eq!(eye.label.as_deref(), Some("The eye"));
    assert_eq!(eye.anchor, Anchor::parse("TCKC:rise").unwrap());
    assert_eq!(eye.around, (-20, 80));
    assert_eq!(
        eye.span,
        Some(
            serde_json::from_value::<SpanOf>(
                serde_json::json!({"by": "ticks", "start": 100, "end": 900})
            )
            .unwrap()
        )
    );
    let paint: PaintFilter =
        serde_json::from_value(serde_json::json!({"channel": "TMSC", "role": "probe"})).unwrap();
    assert_eq!(eye.paint, Some(paint));
    assert_eq!(eye.scale, Some(OverlayScale::Shared));
    let names: Vec<&str> = eye.traces.iter().map(|t| t.channel.as_str()).collect();
    assert_eq!(names, ["V1", "V2", "TMSC"]);
    assert_eq!(eye.traces[0].series.as_deref(), Some("verge"));
    assert_eq!(
        eye.traces[1].colour,
        Some(Colour {
            day: "#d9480f".into(),
            night: "#ff8a50".into()
        })
    );
    assert_eq!(eye.traces[1].dash, Some(vec![2.0, 1.0]));
    assert_eq!(
        eye.traces[2].anchor,
        Some(Anchor::parse("TCKC:fall").unwrap())
    );
    assert_eq!(
        (eye.traces[0].anchor.clone(), eye.traces[0].dash.clone()),
        (None, None)
    );
    // One analog trace or none takes no scale.
    let writes = &got[1];
    assert_eq!(writes.anchor, Anchor::parse("#write").unwrap());
    assert_eq!((writes.around, writes.span.clone()), ((0, 1000), None));
    assert_eq!(
        (writes.label.clone(), writes.paint.clone(), writes.scale),
        (None, None, None)
    );
    assert_eq!(got[2].anchor, Anchor::parse("wire/transfer").unwrap());
    assert_eq!(
        got[2].span,
        Some(
            serde_json::from_value(serde_json::json!({"by": "annotation", "id": "first"})).unwrap()
        )
    );
    // The JSON a page's reader hands over reads the same.
    let text = hand(".3", &format!("{WIRE}{EYE}{WRITES}{TRANSFERS}"));
    let json = serde_json::to_string(&toml::from_str::<serde_json::Value>(&text).unwrap()).unwrap();
    assert_eq!(
        persistences_json(&json, NONE, &header()),
        (got.clone(), Vec::new())
    );
    // And the check passes the file.
    assert_eq!(
        checked(&format!("{EYE}{WRITES}{TRANSFERS}")),
        Vec::<String>::new()
    );
}

/// The shape a table crosses to a page in, as JSON.
#[test]
fn a_table_crosses_as_json_in_its_own_shape() {
    let (got, _) = read(EYE);
    assert_eq!(
        serde_json::to_value(&got[0]).unwrap(),
        serde_json::json!({
            "id": "eye",
            "label": "The eye",
            "anchor": {"by": "edge", "channel": "TCKC", "edge": "rise"},
            "around": [-20, 80],
            "span": {"by": "ticks", "start": 100, "end": 900},
            "paint": {"channel": "TMSC", "role": "probe"},
            "scale": "shared",
            "traces": [
                {"channel": "V1", "series": "verge", "colour": null, "dash": null, "anchor": null},
                {"channel": "V2", "series": null, "colour": {"day": "#d9480f", "night": "#ff8a50"},
                 "dash": [2.0, 1.0], "anchor": null},
                {"channel": "TMSC", "series": null, "colour": null, "dash": null,
                 "anchor": {"by": "edge", "channel": "TCKC", "edge": "fall"}},
            ],
        })
    );
    let back: Persistence = serde_json::from_value(serde_json::to_value(&got[0]).unwrap()).unwrap();
    assert_eq!(back, got[0]);
    assert!(matches!(
        back.anchor,
        Anchor::Edge {
            edge: Edge::Rise,
            ..
        }
    ));
}

#[test]
fn each_broken_rule_is_a_problem_and_its_table_is_left_out() {
    // Each table gives an id but where the case is the id's, so its rule is its only problem.
    let ok = "around = \"-20ns..80ns\"\ntraces = [{ channel = \"TMSC\" }]";
    let bare = format!("anchor = \"TCKC:rise\"\n{ok}");
    let anchored = |anchor: &str| format!("id = \"x\"\nanchor = \"{anchor}\"\n{ok}");
    let traced = |traces: &str| {
        format!("id = \"x\"\nanchor = \"TCKC:rise\"\naround = \"-20ns..80ns\"\ntraces = [{traces}]")
    };
    let five = "{ channel = \"V1\" }, { channel = \"V2\" }, { channel = \"V3\" }, \
                { channel = \"I\" }, { channel = \"P\" }";
    let cases: Vec<(String, &str)> = vec![
        (
            format!("{}\ncolour = \"#000000\"", anchored("TCKC:rise")),
            "unknown field \"colour\"; a persistence table takes id, label, anchor, around, \
             span, paint, scale and traces",
        ),
        // The id.
        (bare.clone(), "id is missing"),
        (format!("id = 3\n{}", bare), "id is not text"),
        (format!("id = \"\"\n{}", bare), "an empty id"),
        (format!("id = \"a b\"\n{}", bare), "id \"a b\" holds whitespace"),
        (format!("id = \"a/b\"\n{}", bare), "id \"a/b\" holds a '/'"),
        (
            format!("id = \"{}\"\n{}", "x".repeat(201), bare),
            "id is longer than 200 bytes",
        ),
        // The label.
        (format!("label = 3\n{}", anchored("TCKC:rise")), "label is not text"),
        (
            format!("label = \"{}\"\n{}", "x".repeat(201), anchored("TCKC:rise")),
            "label is longer than 200 bytes",
        ),
        // The anchor, by the grammar and held to the recording and the analyses.
        (format!("id = \"x\"\n{ok}"), "anchor is missing"),
        (format!("id = \"x\"\nanchor = 3\n{ok}"), "anchor is text"),
        (
            anchored("@first"),
            "anchor \"@first\": a persistence anchor takes no @<id> or @<time>; span narrows the \
             occurrences",
        ),
        (
            anchored("TCKC:up"),
            "anchor \"TCKC:up\": an anchor is <channel>:rise, <channel>:fall or <channel>:edge; \
             <analysis>/<kind>; or #<kind>",
        ),
        (anchored("X9:rise"), "anchor \"X9:rise\": no channel \"X9\""),
        (
            anchored("V1:rise"),
            "anchor \"V1:rise\": \"V1\" is analog, and an edge anchor is a digital channel's",
        ),
        (
            anchored("P:edge"),
            "anchor \"P:edge\": \"P\" is a derived channel, and an edge anchor is a digital \
             channel's",
        ),
        (anchored("nope/transfer"), "anchor \"nope/transfer\": no analysis \"nope\""),
        (
            anchored("run1/CLK"),
            "anchor \"run1/CLK\": no analysis \"run1\"; \"run1/CLK\" is a channel, and an edge \
             anchor ends in :rise, :fall or :edge",
        ),
        // The window.
        ("id = \"x\"\nanchor = \"TCKC:rise\"\ntraces = [{ channel = \"TMSC\" }]".into(), "around is missing"),
        (
            "id = \"x\"\nanchor = \"TCKC:rise\"\naround = 3\ntraces = [{ channel = \"TMSC\" }]".into(),
            "around is text, START..END",
        ),
        (
            "id = \"x\"\nanchor = \"TCKC:rise\"\naround = \"10ns..80ns\"\ntraces = [{ channel = \"TMSC\" }]"
                .into(),
            "around \"10ns..80ns\": starts after the occurrence, at tick 10 from it; START is \
             zero or less",
        ),
        (
            "id = \"x\"\nanchor = \"TCKC:rise\"\naround = \"-20ns..0s\"\ntraces = [{ channel = \"TMSC\" }]"
                .into(),
            "around \"-20ns..0s\": ends at or before the occurrence, at tick 0 from it; END is \
             after it",
        ),
        // The span.
        (format!("span = 3\n{}", anchored("TCKC:rise")), "span is text, START..END or @<id>"),
        (
            format!("span = \"0s..2ms\"\n{}", anchored("TCKC:rise")),
            "span \"0s..2ms\": ticks 0 to 2000000 fall outside the capture, 0..1000000",
        ),
        (
            format!("span = \"@\"\n{}", anchored("TCKC:rise")),
            "span \"@\": @ names no annotation; give its id, @<id>",
        ),
        // The paint.
        (format!("paint = \"TMSC\"\n{}", anchored("TCKC:rise")), "paint: a table, { channel, role }"),
        (
            format!("paint = {{ channel = \"TMSC\", role = \"probe\", shade = 1 }}\n{}", anchored("TCKC:rise")),
            "paint: unknown field \"shade\"; paint takes channel and role",
        ),
        (
            format!("paint = {{ role = \"probe\" }}\n{}", anchored("TCKC:rise")),
            "paint: channel is missing",
        ),
        (
            format!("paint = {{ channel = \"TMSC\", role = 3 }}\n{}", anchored("TCKC:rise")),
            "paint: role is a name",
        ),
        (
            format!("paint = {{ channel = \"X9\", role = \"probe\" }}\n{}", anchored("TCKC:rise")),
            "paint: no channel \"X9\"",
        ),
        (
            format!("paint = {{ channel = \"P\", role = \"probe\" }}\n{}", anchored("TCKC:rise")),
            "paint: \"P\" is a derived channel, and a view's paint is another channel's",
        ),
        (
            format!("paint = {{ channel = \"TMSC\", role = \"Probe\" }}\n{}", anchored("TCKC:rise")),
            "paint: role \"Probe\": a name is lower-case letters, digits and '_', starting with a \
             letter",
        ),
        // The traces.
        ("id = \"x\"\nanchor = \"TCKC:rise\"\naround = \"-20ns..80ns\"".into(), "traces is missing"),
        (
            "id = \"x\"\nanchor = \"TCKC:rise\"\naround = \"-20ns..80ns\"\ntraces = \"TMSC\"".into(),
            "traces is a list of tables",
        ),
        (traced(""), "traces names no channel"),
        (
            traced(&vec!["{ channel = \"TMSC\" }"; 17].join(", ")),
            "traces names 17 channels, more than 16",
        ),
        // Traces not read leave the scale unheld to their count.
        (
            format!(
                "scale = \"own\"\n{}",
                traced(&vec!["{ channel = \"V1\" }"; 17].join(", "))
            ),
            "traces names 17 channels, more than 16",
        ),
        (traced("\"TMSC\""), "a trace is a table"),
        (
            traced("{ name = \"TMSC\" }"),
            "a trace: unknown field \"name\"; a trace takes channel, series, colour, dash and \
             anchor",
        ),
        (traced("{ series = \"verge\" }"), "a trace names no channel"),
        (traced("{ channel = 3 }"), "a trace's channel is a name"),
        (traced("{ channel = \"X9\" }"), "no channel \"X9\""),
        (
            format!(
                "scale = \"own\"\n{}",
                traced("{ channel = \"V1\" }, { channel = \"X9\" }")
            ),
            "no channel \"X9\"",
        ),
        (
            traced("{ channel = \"TMSC\" }, { channel = \"TMSC\" }"),
            "\"TMSC\" is named twice under one anchor",
        ),
        // The table's anchor, given again, is the one a trace without its own is under.
        (
            traced("{ channel = \"TMSC\" }, { channel = \"TMSC\", anchor = \"TCKC:rise\" }"),
            "\"TMSC\" is named twice under one anchor",
        ),
        (
            traced("{ channel = \"TMSC\", series = \"Verge\" }"),
            "\"TMSC\": a series is lower-case letters, digits, '_' and '-', starting with a letter",
        ),
        (traced("{ channel = \"TMSC\", colour = \"red\" }"), "\"TMSC\": colour is"),
        (
            traced("{ channel = \"TMSC\", dash = [1] }"),
            "\"TMSC\": dash is (dash, gap) pairs",
        ),
        (
            traced("{ channel = \"TMSC\", anchor = \"V1:rise\" }"),
            "\"TMSC\": anchor \"V1:rise\": \"V1\" is analog, and an edge anchor is a digital \
             channel's",
        ),
        (
            traced("{ channel = \"TMSC\", anchor = \"@first\" }"),
            "\"TMSC\": anchor \"@first\": a persistence anchor takes no @<id> or @<time>",
        ),
        (traced("{ channel = \"TMSC\", anchor = 3 }"), "\"TMSC\": anchor is text"),
        // The scale.
        (
            traced("{ channel = \"V1\" }, { channel = \"V2\" }"),
            "scale is missing: \"shared\" for one range over every analog trace, \"own\" for one \
             each",
        ),
        (
            format!("scale = \"own\"\n{}", traced("{ channel = \"V1\" }, { channel = \"TMSC\" }")),
            "scale is for two or more analog or derived traces, and this table has 1",
        ),
        (
            format!("scale = \"own\"\n{}", traced("{ channel = \"TMSC\" }")),
            "scale is for two or more analog or derived traces, and this table has 0",
        ),
        (
            format!("scale = \"both\"\n{}", traced("{ channel = \"V1\" }, { channel = \"V2\" }")),
            "scale is \"shared\" or \"own\"",
        ),
        (
            format!("scale = \"shared\"\n{}", traced("{ channel = \"V1\" }, { channel = \"I\" }")),
            "a shared scale takes channels of one unit: \"V1\" is in \"V\", \"I\" in \"A\"",
        ),
        (
            format!("scale = \"own\"\n{}", traced(five)),
            "\"P\": an analog trace past the fourth needs a dash of its own",
        ),
    ];
    for (table, says) in &cases {
        // The broken table first, then a good one: the good one is kept.
        let (got, problems) = read(&format!("\n[[persistence]]\n{table}\n{WRITES}"));
        assert!(
            matches!(&problems[..], [p] if p.starts_with("persistence 1") && p.contains(says)),
            "{table}: {problems:?}"
        );
        assert_eq!(got.len(), 1, "{table}: {problems:?}");
        assert_eq!(got[0].id, "writes", "{table}");
        // The check names the same problem.
        let checked = checked(&format!("\n[[persistence]]\n{table}\n"));
        assert!(
            checked.iter().any(|p| p.contains(says)),
            "{table}: {checked:?}"
        );
    }
    // A problem names the table by its id where it gives one that reads.
    let (_, problems) = read(
        "\n[[persistence]]\nid = \"eye\"\nanchor = \"X9:rise\"\n\
                              around = \"-20ns..80ns\"\ntraces = [{ channel = \"TMSC\" }]\n",
    );
    assert_eq!(
        problems,
        ["persistence 1 (\"eye\"): anchor \"X9:rise\": no channel \"X9\""]
    );
    // A table that isn't one.
    let (got, problems) = persistences(
        &hand(".3", "").replacen("\n[[role]]", "persistence = [3]\n\n[[role]]", 1),
        NONE,
        &header(),
    );
    assert_eq!(
        (got.len(), problems),
        (0, vec!["persistence 1: not a table".to_owned()])
    );
    // A fifth analog trace with a dash of its own, and a fifth trace that's digital, are no
    // problem.
    let dashed = five.replace("\"P\" }", "\"P\", dash = [3, 1] }");
    let (_, problems) = read(&format!(
        "\n[[persistence]]\nscale = \"own\"\n{}\n",
        traced(&dashed)
    ));
    assert_eq!(problems, Vec::<String>::new());
    let digital = five.replace("\"P\" }", "\"TMSC\" }");
    let (_, problems) = read(&format!(
        "\n[[persistence]]\nscale = \"own\"\n{}\n",
        traced(&digital)
    ));
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn a_channel_is_traced_twice_only_under_two_anchors() {
    let table = |traces: &str| {
        format!(
            "\n[[persistence]]\nid = \"a\"\nanchor = \"TCKC:rise\"\naround = \"-20ns..80ns\"\n\
             traces = [{traces}]\n"
        )
    };
    let (got, problems) = read(&table(
        "{ channel = \"TMSC\" }, { channel = \"TMSC\", anchor = \"TCKC:fall\" }",
    ));
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(got[0].traces.len(), 2);
    let (_, problems) = read(&table(
        "{ channel = \"TMSC\", anchor = \"#write\" }, { channel = \"TMSC\", anchor = \"#write\" }",
    ));
    assert_eq!(
        problems,
        ["persistence 1 (\"a\"): \"TMSC\" is named twice under one anchor"]
    );
}

#[test]
fn an_id_is_one_tables_only() {
    let again = WRITES.replace(
        "traces = [{ channel = \"TCKC\" }]",
        "traces = [{ channel = \"TMSC\" }]",
    );
    let (got, problems) = read(&format!("{WRITES}{again}"));
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].traces[0].channel, "TCKC");
    assert_eq!(problems, ["persistence 2 (\"writes\"): id is used twice"]);
    // A table left out takes no id: one after it may give it.
    let broken = WRITES.replace("#write", "X9:rise");
    let (got, problems) = read(&format!("{broken}{again}"));
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].traces[0].channel, "TMSC");
    assert_eq!(
        problems,
        ["persistence 1 (\"writes\"): anchor \"X9:rise\": no channel \"X9\""]
    );
}

/// A decoded anchor's analysis is a `[[decode]]` table the file keeps: not one it leaves out, and
/// not one of a file that declares none.
#[test]
fn a_decoded_anchor_names_an_analysis_the_file_keeps() {
    let broken = "\n[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
                  inputs = { SWCLK = \"X9\", SWDIO = \"TMSC\" }\n";
    let table = "\n[[persistence]]\nid = \"t\"\nanchor = \"wire/transfer\"\n\
                 around = \"-1us..1us\"\ntraces = [{ channel = \"TMSC\" }]\n";
    let (got, problems) = persistences(&hand(".3", &format!("{broken}{table}")), NONE, &header());
    assert!(got.is_empty());
    assert!(
        problems.contains(
            &"persistence 1 (\"t\"): anchor \"wire/transfer\": names analysis \"wire\", which is \
              left out"
                .to_owned()
        ),
        "{problems:?}"
    );
    let (got, problems) = persistences(&hand(".3", table), NONE, &header());
    assert!(got.is_empty());
    assert_eq!(
        problems,
        ["persistence 1 (\"t\"): anchor \"wire/transfer\": no analysis \"wire\""]
    );
}

/// A paint's role is one the sidecar declares, in the hand-written file or a generator's first
/// line. Where the file keeps a `[[decode]]` table, any role passes: its decoder may declare it,
/// which binding the analysis checks.
#[test]
fn a_paint_role_is_declared_or_left_to_the_analyses() {
    let table = |role: &str| {
        format!(
            "\n[[persistence]]\nid = \"p\"\nanchor = \"TCKC:rise\"\naround = \"-20ns..80ns\"\n\
             paint = {{ channel = \"TMSC\", role = \"{role}\" }}\ntraces = [{{ channel = \"TMSC\" }}]\n"
        )
    };
    let undeclared = "persistence 1 (\"p\"): paint: no role \"host\": the sidecar declares none \
                      of that name, and runs no analysis whose decoder could";
    let (got, problems) = persistences(&hand(".3", &table("host")), NONE, &header());
    assert_eq!((got.len(), problems), (0, vec![undeclared.to_owned()]));
    let (got, problems) = persistences(&hand(".3", &table("probe")), NONE, &header());
    assert_eq!((got.len(), problems), (1, Vec::<String>::new()));
    // A role a generator's first line declares.
    let text = hand(".3", &table("host")).replacen(
        "recording_id",
        "include = [\"rec.gen.jsonl\"]\nrecording_id",
        1,
    );
    let generated = format!(
        "{{\"format\": \"tickwave-annotations/1.1\", \"source\": \"gen\", \"recording_id\": \
         \"{ID}\", \"role\": [{{\"name\": \"host\"}}]}}\n"
    );
    let included = [Included {
        name: "rec.gen.jsonl",
        text: &generated,
    }];
    let (got, problems) = persistences(&text, &included, &header());
    assert_eq!((got.len(), problems), (1, Vec::<String>::new()));
    assert!(resolve(&text, &included, &header(), None).is_ok());
    // Any role, where an analysis is kept; none where the only one is left out.
    let (got, problems) = read(&table("host"));
    assert_eq!((got.len(), problems), (1, Vec::<String>::new()));
    let broken = WIRE.replace("\"TCKC\"", "\"X9\"");
    let (got, problems) = persistences(
        &hand(".3", &format!("{broken}{}", table("host"))),
        NONE,
        &header(),
    );
    assert!(got.is_empty());
    assert!(problems.contains(&undeclared.to_owned()), "{problems:?}");
}

/// `@<id>` names an annotation the sidecar holds: a hand-written one, an alias of a decoded
/// item, or a generated one by its full id. `resolve` checks it, which reads every annotation;
/// `persistences` keeps the table.
#[test]
fn a_span_names_an_annotation_the_sidecar_holds() {
    let span = |id: &str| TRANSFERS.replace("@first", &format!("@{id}"));
    assert_eq!(checked(&span("first")), Vec::<String>::new());
    assert_eq!(
        checked(&span("nope")),
        ["persistence 1 (\"transfers\"): span names no annotation \"nope\""]
    );
    let (got, problems) = read(&span("nope"));
    assert_eq!((got.len(), problems), (1, Vec::<String>::new()));
    // An alias of a decoded item.
    let alias = "\n[[annotation]]\nid = \"one-read\"\nref = \"wire/transfer/100\"\n";
    assert_eq!(
        checked(&format!("{alias}{}", span("one-read"))),
        Vec::<String>::new()
    );
    // A generated annotation, by its full id, whole and read apart.
    let text = hand(".3", &format!("{WIRE}{}", span("gen/a/100"))).replacen(
        "recording_id",
        "include = [\"rec.gen.jsonl\"]\nrecording_id",
        1,
    );
    let generated = format!(
        "{{\"format\": \"tickwave-annotations/1\", \"source\": \"gen\", \"recording_id\": \
         \"{ID}\"}}\n{{\"id\": \"a/100\", \"start\": 100, \"channels\": [\"TCKC\"]}}\n"
    );
    let included = [Included {
        name: "rec.gen.jsonl",
        text: &generated,
    }];
    assert!(resolve(&text, &included, &header(), None).is_ok());
    let lenient = resolve_lenient(&text, &included, &header(), None);
    assert_eq!(lenient.problems, Vec::<String>::new());
    let head = [Included {
        name: "rec.gen.jsonl",
        text: generated.lines().next().unwrap(),
    }];
    let annotation = resolve(&text, &included, &header(), None)
        .unwrap()
        .annotations[1]
        .clone();
    let found = |id: &str| (id == "gen/a/100").then(|| annotation.clone());
    let apart = resolve_apart(&text, &head, &header(), &found);
    assert_eq!(apart.problems, Vec::<String>::new());
    let nothing = |_: &str| None;
    let apart = resolve_apart(&text, &head, &header(), &nothing);
    assert_eq!(
        apart.problems,
        ["persistence 1 (\"transfers\"): span names no annotation \"gen/a/100\""]
    );
}

#[test]
fn a_file_holds_at_most_64_tables() {
    let tables: String = (0..65)
        .map(|k| WRITES.replace("\"writes\"", &format!("\"t{k}\"")))
        .collect();
    let (got, problems) = read(&tables);
    assert_eq!(got.len(), 64);
    assert_eq!(
        problems,
        ["the TOML file holds 65 [[persistence]] tables, more than 64"]
    );
    // The 65th isn't read: broken, it's named in no problem.
    let broken = format!(
        "{}{}",
        &tables[..tables.rfind("\n[[persistence]]").unwrap()],
        WRITES.replace("#write", "X9:rise")
    );
    let (got, problems) = read(&broken);
    assert_eq!(got.len(), 64);
    assert_eq!(problems.len(), 1, "{problems:?}");
    // Sixty-four are no problem.
    let (got, problems) = read(&tables[..tables.rfind("\n[[persistence]]").unwrap()]);
    assert_eq!((got.len(), problems), (64, Vec::<String>::new()));
}

#[test]
fn a_file_of_minor_version_0_to_2_holds_no_table() {
    for minor in ["", ".1", ".2"] {
        let (got, problems) = persistences(&hand(minor, WRITES), NONE, &header());
        assert!(got.is_empty(), "{minor}");
        assert_eq!(
            problems,
            ["the TOML file: [[persistence]] needs format \"tickwave-annotations/1.3\""],
            "{minor}"
        );
        // One problem, and the rest of the file reads.
        let checked = resolve(&hand(minor, WRITES), NONE, &header(), None).unwrap_err();
        assert_eq!(
            checked,
            ["the TOML file: [[persistence]] needs format \"tickwave-annotations/1.3\""],
            "{minor}"
        );
        let lenient = resolve_lenient(&hand(minor, WRITES), NONE, &header(), None);
        assert_eq!(lenient.annotations.len(), 1, "{minor}");
        // Its tables aren't read: a broken one gives no problem of its own.
        let broken = WRITES.replace("#write", "X9:rise");
        let (_, problems) = persistences(&hand(minor, &broken), NONE, &header());
        assert_eq!(problems.len(), 1, "{minor}");
    }
    // A file of those versions with none is no problem.
    for minor in ["", ".1", ".2", ".3"] {
        assert_eq!(
            persistences(&hand(minor, ""), NONE, &header()),
            (Vec::new(), Vec::new()),
            "{minor}"
        );
        assert!(
            resolve(&hand(minor, ""), NONE, &header(), None).is_ok(),
            "{minor}"
        );
    }
}

#[test]
fn a_later_minor_versions_keys_in_a_table_are_left_out_with_a_note() {
    // A 1.9 file's table, paint and trace keys this reader doesn't know: left out, each noted,
    // and the table kept.
    let later = "\n[[persistence]]\nid = \"eye\"\nanchor = \"TCKC:rise\"\naround = \"-20ns..80ns\"\n\
                 stride = 2\npaint = { channel = \"TMSC\", role = \"probe\", shade = 1 }\n\
                 traces = [{ channel = \"TMSC\", width = 2 }]\n";
    let text = hand(".9", later);
    let (got, problems) = persistences(&text, NONE, &header());
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(got.len(), 1);
    let noted = notes(&text, NONE);
    for key in [
        "persistence.stride",
        "persistence.paint.shade",
        "persistence.traces.width",
    ] {
        assert!(noted.iter().any(|n| n.contains(key)), "{key}: {noted:?}");
    }
    // In its own version each is a problem.
    let (_, problems) = persistences(&hand(".3", later), NONE, &header());
    assert!(
        problems
            .iter()
            .any(|p| p.contains("unknown field \"stride\"")),
        "{problems:?}"
    );
    // A 1.3 file's tables are no note at this version.
    assert_eq!(notes(&hand(".3", WRITES), NONE), Vec::<String>::new());
}

/// A channel of a kind this version doesn't know may be a digital one to a later version: an
/// anchor or a trace naming it is held to no kind (FORMAT.md, "Unavailable channels").
#[test]
fn a_channel_of_a_kind_this_version_doesnt_know_is_held_to_no_kind() {
    let mut h = header();
    let mut later = h.channels[0].clone();
    later.name = "W".into();
    later.data = ChannelKind::Other {
        kind: "spectrum".into(),
    };
    h.channels.push(later);
    let table = "\n[[persistence]]\nid = \"w\"\nanchor = \"W:rise\"\naround = \"-20ns..80ns\"\n\
                 traces = [{ channel = \"W\" }, { channel = \"V1\" }]\n";
    let (got, problems) = persistences(&hand(".3", table), NONE, &h);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(got[0].traces[0].channel, "W");
    // It may be analog too: with one analog trace, it may make up the two a scale is for.
    let scaled = table.replace("traces", "scale = \"own\"\ntraces");
    let (got, problems) = persistences(&hand(".3", &scaled), NONE, &h);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(got[0].scale, Some(OverlayScale::Own));
}
