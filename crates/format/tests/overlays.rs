//! Overlays (ANNOTATIONS.md, "Overlays"): the hand-written file's `[[overlay]]` tables, held to
//! the recording; each broken rule a problem the check names, its overlay left out and the rest
//! kept; and the versions that may hold them.

use escapement_tickwave_format::annotations::{
    Colour, Included, Overlay, OverlayScale, notes, overlays, overlays_json, resolve,
};
use escapement_tickwave_format::header::{ChannelKind, Header};

mod common;

const ID: &str = "blake3:00ff000000000000000000000000000000000000000000000000000000000000";

/// TCKC and TMSC, digital; V1 to V3 in volts and I in amps, analog; and P, I × V1 in watts.
fn header() -> Header {
    let mut h = common::header(1_000_000, ["TCKC", "TMSC"], ID);
    for (name, unit) in [("V1", "V"), ("V2", "V"), ("V3", "V"), ("I", "A")] {
        h = common::with_analog(h, name, unit);
    }
    let p =
        serde_json::json!({"name": "P", "unit": "W", "op": "multiply", "operands": ["I", "V1"]});
    h.derived.push(serde_json::from_value(p).unwrap());
    h
}

fn hand(minor: &str, tables: &str) -> String {
    format!("format = \"tickwave-annotations/1{minor}\"\nrecording_id = \"{ID}\"\n{tables}")
}

const SUPPLY: &str = "\n[[overlay]]\nlabel = \"Supply\"\nscale = \"shared\"\n\
    traces = [{ channel = \"V1\", series = \"verge\" }, { channel = \"V2\", colour = [\"#D9480F\", \"#ff8a50\"], dash = [2, 1] }]\n";
const MIXED: &str =
    "\n[[overlay]]\nscale = \"own\"\ntraces = [{ channel = \"I\" }, { channel = \"P\" }]\n";

#[test]
fn an_overlay_reads_its_label_scale_and_traces_in_order() {
    let (got, problems) = overlays(&hand(".2", &format!("{SUPPLY}{MIXED}")), &header());
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(got.len(), 2);
    let s = &got[0];
    assert_eq!(s.label.as_deref(), Some("Supply"));
    assert_eq!(s.scale, OverlayScale::Shared);
    let names: Vec<&str> = s.traces.iter().map(|t| t.channel.as_str()).collect();
    assert_eq!(names, ["V1", "V2"]);
    assert_eq!(s.traces[0].series.as_deref(), Some("verge"));
    assert_eq!(
        s.traces[1].colour,
        Some(Colour {
            day: "#d9480f".into(),
            night: "#ff8a50".into()
        })
    );
    assert_eq!(s.traces[1].dash, Some(vec![2.0, 1.0]));
    assert_eq!(
        (s.traces[0].colour.clone(), s.traces[0].dash.clone()),
        (None, None)
    );
    // Own scales take channels of different units, a derived one among them.
    assert_eq!(got[1].scale, OverlayScale::Own);
    assert_eq!(got[1].label, None);
    // The JSON a page's reader hands over reads the same.
    let json = serde_json::to_string(
        &toml::from_str::<serde_json::Value>(&hand(".2", &format!("{SUPPLY}{MIXED}"))).unwrap(),
    )
    .unwrap();
    assert_eq!(overlays_json(&json, &header()), (got.clone(), Vec::new()));
    // And the check passes the file.
    assert!(resolve(&hand(".2", SUPPLY), &[], &header(), None).is_ok());
}

/// A page's `series` and a chart's `colour` take the same letters (web/test/time.test.ts,
/// testdata/charts/refused.json).
#[test]
fn a_series_name_takes_lower_case_letters_digits_underscores_and_hyphens() {
    let named = |series: &str| {
        let (got, problems) = read(&format!(
            "\n[[overlay]]\nscale = \"shared\"\ntraces = [{{ channel = \"V1\", series = \"{series}\" }}, \
             {{ channel = \"V2\" }}]\n"
        ));
        assert_eq!(
            got.is_empty(),
            !problems.is_empty(),
            "{series}: {problems:?}"
        );
        got.into_iter()
            .next()
            .and_then(|o| o.traces[0].series.clone())
    };
    for series in ["verge", "verge-2", "verge_2", "v2-a_b"] {
        assert_eq!(named(series).as_deref(), Some(series));
    }
    for series in [
        "", "Verge", "2verge", "-verge", "_verge", "verge 2", "vergé",
    ] {
        assert_eq!(named(series), None, "{series}");
    }
}

/// The problems `tables` give in a 1.2 file, and the overlays kept.
fn read(tables: &str) -> (Vec<Overlay>, Vec<String>) {
    overlays(&hand(".2", tables), &header())
}

#[test]
fn each_broken_rule_is_a_problem_and_its_overlay_is_left_out() {
    let cases: [(&str, &str); 16] = [
        (
            "scale = \"shared\"\ntraces = [{ channel = \"V1\" }, { channel = \"V2\" }]\ncolour = \"#000000\"",
            "unknown field \"colour\"",
        ),
        (
            "traces = [{ channel = \"V1\" }, { channel = \"V2\" }]",
            "scale is missing",
        ),
        (
            "scale = \"both\"\ntraces = [{ channel = \"V1\" }, { channel = \"V2\" }]",
            "scale is \"shared\" or \"own\"",
        ),
        (
            "scale = \"own\"\ntraces = [{ channel = \"V1\" }]",
            "fewer than two",
        ),
        ("scale = \"own\"", "traces is missing"),
        (
            "scale = \"own\"\ntraces = \"V1\"",
            "traces is a list of tables",
        ),
        (
            "scale = \"own\"\ntraces = [{ channel = \"V1\" }, { channel = \"V9\" }]",
            "no channel \"V9\"",
        ),
        (
            "scale = \"own\"\ntraces = [{ channel = \"V1\" }, { channel = \"TCKC\" }]",
            "\"TCKC\" is not an analog or derived channel",
        ),
        (
            "scale = \"own\"\ntraces = [{ channel = \"V1\" }, { channel = \"V1\" }]",
            "\"V1\" is named twice",
        ),
        (
            "scale = \"own\"\ntraces = [{ channel = \"V1\" }, { name = \"V2\" }]",
            "unknown field \"name\"",
        ),
        (
            "scale = \"own\"\ntraces = [{ channel = \"V1\" }, {}]",
            "names no channel",
        ),
        (
            "scale = \"own\"\ntraces = [{ channel = \"V1\", series = \"Verge\" }, { channel = \"V2\" }]",
            "a series is lower-case",
        ),
        (
            "scale = \"own\"\ntraces = [{ channel = \"V1\", colour = \"red\" }, { channel = \"V2\" }]",
            "colour is",
        ),
        (
            "scale = \"own\"\ntraces = [{ channel = \"V1\", dash = [1] }, { channel = \"V2\" }]",
            "dash is (dash, gap) pairs",
        ),
        (
            "scale = \"shared\"\ntraces = [{ channel = \"V1\" }, { channel = \"I\" }]",
            "a shared scale takes channels of one unit",
        ),
        (
            "label = 3\nscale = \"own\"\ntraces = [{ channel = \"V1\" }, { channel = \"V2\" }]",
            "label is not text",
        ),
    ];
    for (table, says) in cases {
        // The broken table first, then a good one: the good one is kept.
        let (got, problems) = read(&format!("\n[[overlay]]\n{table}\n{MIXED}"));
        assert!(
            problems
                .iter()
                .any(|p| p.starts_with("overlay 1: ") && p.contains(says)),
            "{table}: {problems:?}"
        );
        assert_eq!(got.len(), 1, "{table}");
        assert_eq!(got[0].traces[0].channel, "I", "{table}");
        // The check names the same problem.
        let checked = resolve(
            &hand(".2", &format!("\n[[overlay]]\n{table}\n")),
            &[],
            &header(),
            None,
        );
        assert!(
            checked.unwrap_err().iter().any(|p| p.contains(says)),
            "{table}"
        );
    }
    // A label too long.
    let long = format!(
        "label = \"{}\"\nscale = \"own\"\ntraces = [{{ channel = \"V1\" }}, {{ channel = \"V2\" }}]",
        "x".repeat(201)
    );
    assert_eq!(
        read(&format!("\n[[overlay]]\n{long}\n")).1,
        ["overlay 1: label is longer than 200 bytes"]
    );
}

#[test]
fn a_channel_is_in_one_overlay_at_most() {
    let again = "\n[[overlay]]\nlabel = \"Again\"\nscale = \"own\"\ntraces = [{ channel = \"V2\" }, { channel = \"I\" }]\n";
    let (got, problems) = read(&format!("{SUPPLY}{again}"));
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].label.as_deref(), Some("Supply"));
    assert_eq!(
        problems,
        ["overlay 2 (\"Again\"): \"V2\" is in an overlay before this one"]
    );
    // An overlay left out holds no channel: one after it may take its channels.
    let broken =
        "\n[[overlay]]\nscale = \"own\"\ntraces = [{ channel = \"V1\" }, { channel = \"V9\" }]\n";
    let (got, _) = read(&format!("{broken}{SUPPLY}"));
    assert_eq!(got.len(), 1);
}

#[test]
fn a_file_holds_at_most_64_overlays() {
    // Past the first, each overlay's two channels are taken already: two problems each, and one
    // for the count.
    let tables: String = (0..65).map(|_| MIXED).collect();
    let (got, problems) = read(&tables);
    assert_eq!(got.len(), 1);
    assert!(
        problems[0].contains("65 [[overlay]] tables, more than 64"),
        "{:?}",
        problems[0]
    );
    // The 65th isn't read, so it is named in no problem.
    assert_eq!(problems.len(), 1 + 63 * 2);
    assert!(!problems.iter().any(|p| p.starts_with("overlay 65")));
}

#[test]
fn a_file_of_minor_version_0_or_1_holds_no_overlay() {
    for minor in ["", ".1"] {
        let (got, problems) = overlays(&hand(minor, SUPPLY), &header());
        assert!(got.is_empty(), "{minor}");
        assert_eq!(
            problems,
            ["the TOML file: [[overlay]] needs format \"tickwave-annotations/1.2\""],
            "{minor}"
        );
        let checked = resolve(&hand(minor, SUPPLY), &[], &header(), None).unwrap_err();
        assert!(
            checked.iter().any(|p| p.contains("needs format")),
            "{minor}: {checked:?}"
        );
    }
    // A 1.2 file with none is no problem, and nor is a 1.1 file with none.
    assert_eq!(
        overlays(&hand(".2", ""), &header()),
        (Vec::new(), Vec::new())
    );
    assert!(resolve(&hand(".1", ""), &[], &header(), None).is_ok());
}

#[test]
fn a_later_minor_versions_keys_in_an_overlay_are_left_out_with_a_note() {
    // A 1.9 file's overlay and trace keys this reader doesn't know: left out, each noted, and
    // the overlay kept. (A 1.1 reader leaves out a 1.2 file's `overlay` as a top-level key it
    // doesn't know, the rule `[[chart]]` in a 1.9 file tests in annotations.rs.)
    let later = "\n[[overlay]]\nscale = \"own\"\nstacked = true\n\
                 traces = [{ channel = \"I\", width = 2 }, { channel = \"P\" }]\n";
    let text = hand(".9", later);
    let (got, problems) = overlays(&text, &header());
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(got.len(), 1);
    let noted = notes(&text, &[] as &[Included<'_>]);
    assert!(
        noted.iter().any(|n| n.contains("overlay.stacked")),
        "{noted:?}"
    );
    assert!(
        noted.iter().any(|n| n.contains("overlay.traces.width")),
        "{noted:?}"
    );
    // In its own version the same keys are problems.
    let (_, problems) = overlays(&hand(".2", later), &header());
    assert!(
        problems
            .iter()
            .any(|p| p.contains("unknown field \"stacked\"")),
        "{problems:?}"
    );
}

#[test]
fn a_trace_past_the_fourth_gives_its_own_dash() {
    let five = |last: &str| {
        format!(
            "\n[[overlay]]\nscale = \"own\"\ntraces = [{{ channel = \"V1\" }}, {{ channel = \"V2\" }}, \
             {{ channel = \"V3\" }}, {{ channel = \"I\" }}, {{ channel = \"P\"{last} }}]\n"
        )
    };
    let (got, problems) = read(&five(", dash = [3, 1]"));
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(got[0].traces.len(), 5);
    // The second to fourth take the views' own; the fifth has none to take.
    let (got, problems) = read(&five(""));
    assert!(got.is_empty());
    assert_eq!(
        problems,
        ["overlay 1: \"P\": a trace past the fourth needs a dash of its own"]
    );
    // Four with none is no problem.
    let four = "\n[[overlay]]\nscale = \"own\"\ntraces = [{ channel = \"V1\" }, { channel = \"V2\" }, \
                { channel = \"V3\" }, { channel = \"I\" }]\n";
    assert_eq!(read(four).1, Vec::<String>::new());
}

/// A channel of a kind this version doesn't know may be an analog one to a later version: an
/// overlay naming it is held to no kind and no unit for it (FORMAT.md, "Unavailable channels").
#[test]
fn a_channel_of_a_kind_this_version_doesnt_know_is_held_to_no_kind_or_unit() {
    let mut h = header();
    let mut later = h.channels[0].clone();
    later.name = "W".into();
    later.data = ChannelKind::Other {
        kind: "spectrum".into(),
    };
    h.channels.push(later);
    let table = "\n[[overlay]]\nscale = \"shared\"\ntraces = [{ channel = \"V1\" }, { channel = \"W\" }, \
                 { channel = \"V2\" }]\n";
    let (got, problems) = overlays(&hand(".2", table), &h);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(got[0].traces[1].channel, "W");
    // The units it knows are still held to one.
    let mixed = table.replace("\"V2\"", "\"I\"");
    let (_, problems) = overlays(&hand(".2", &mixed), &h);
    assert_eq!(
        problems,
        [
            "overlay 1: a shared scale takes channels of one unit: \"V1\" is in \"V\", \"I\" in \"A\""
        ]
    );
}
