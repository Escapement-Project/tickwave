//! Every example in ANNOTATIONS.md reads as the reader reads a sidecar: each block, under the
//! heading it sits beneath, resolved, its roles, view or analyses read, with no problem. A block
//! under a heading this test has no rule for fails it, so a new example comes with its check.

use std::collections::BTreeMap;

use escapement_tickwave_format::annotations::{
    Included, OverlayScale, analyses, generator_roles, generator_source, overlays, persistences,
    resolve, roles, view,
};
use escapement_tickwave_format::header::Header;

mod common;

const DOC: &str = include_str!("../../../ANNOTATIONS.md");

/// The examples shorten a content id as `blake3:4f2a…`.
const SHORT_ID: &str = "blake3:4f2a…";

fn full_id() -> String {
    format!("blake3:4f2a{}", "0".repeat(60))
}

/// The examples' recording: SWCLK and SWDIO, 1 s at 1 ns a tick.
fn header() -> Header {
    common::header(1_000_000_000, ["SWCLK", "SWDIO"], &full_id())
}

/// Each fenced block: the heading it sits under, its language (empty for none) and its text, with
/// the short content id made whole.
fn blocks() -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut heading = String::new();
    let mut open: Option<(String, String)> = None;
    for line in DOC.lines() {
        match (&mut open, line.strip_prefix("```")) {
            (None, Some(lang)) => open = Some((lang.to_owned(), String::new())),
            (Some(_), Some("")) => {
                let (lang, text) = open.take().unwrap();
                out.push((heading.clone(), lang, text.replace(SHORT_ID, &full_id())));
            }
            (Some((_, text)), _) => {
                text.push_str(line);
                text.push('\n');
            }
            (None, None) => {
                if let Some(h) = line.strip_prefix("## ") {
                    heading = h.to_owned();
                }
            }
        }
    }
    assert!(open.is_none(), "a block is left open");
    out
}

/// The block under `heading`, the `n`th there.
fn block(all: &[(String, String, String)], heading: &str, n: usize) -> String {
    all.iter()
        .filter(|(h, ..)| h == heading)
        .nth(n)
        .unwrap_or_else(|| panic!("no block {n} under {heading:?}"))
        .2
        .clone()
}

/// A hand-written file of minor version `minor` around `body`, including `rec.wire_swd.jsonl`.
fn around(minor: &str, body: &str) -> String {
    format!(
        "format = \"tickwave-annotations/1{minor}\"\nrecording_id = \"{}\"\n\
         include = [\"rec.wire_swd.jsonl\"]\n\n{body}",
        full_id()
    )
}

#[test]
fn every_example_in_annotations_md_reads() {
    let all = blocks();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (heading, lang, _) in &all {
        let want = match heading.as_str() {
            "The hand-written file"
            | "Roles"
            | "The stored view"
            | "Decoding"
            | "Decoded items"
            | "Overlays"
            | "Persistence"
            | "Values" => "toml",
            "A generator's file" => "",
            other => panic!("an example under {other:?}, which this test has no rule for"),
        };
        assert_eq!(lang, want, "{heading}");
        *counts.entry(heading).or_default() += 1;
    }
    assert_eq!(
        counts,
        BTreeMap::from([
            ("A generator's file", 2),
            ("Decoded items", 1),
            ("Decoding", 1),
            ("Overlays", 1),
            ("Persistence", 1),
            ("Roles", 1),
            ("The hand-written file", 1),
            ("The stored view", 1),
            ("Values", 1),
        ])
    );
    let h = header();

    // The generator's file and the hand-written file that includes it resolve together.
    let generated = block(&all, "A generator's file", 0);
    let inc = [Included {
        name: "rec.wire_swd.jsonl",
        text: &generated,
    }];
    let hand = block(&all, "The hand-written file", 0);
    let got = resolve(&hand, &inc, &h, Some("rec.tickwave")).unwrap();
    let ids: Vec<&str> = got.annotations.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "read-ack-check",
            "first-misread",
            "wire_swd/misread/412093311"
        ]
    );

    // A first line that declares roles.
    let head = block(&all, "A generator's file", 1);
    assert_eq!(generator_source(&head).as_deref(), Some("wire_swd"));
    assert_eq!(generator_roles(&head).len(), 2);
    let declaring = [Included {
        name: "rec.wire_swd.jsonl",
        text: &head,
    }];
    let (declared, problems) = roles(&around("", ""), &declaring);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(declared.len(), 2);

    // A role table.
    let (declared, problems) = roles(&around("", &block(&all, "Roles", 0)), &inc);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(declared[0].name, "neither");

    // The stored view.
    let stored = around("", &block(&all, "The stored view", 0));
    assert!(view(&stored, &h).unwrap().is_some());
    resolve(&stored, &inc, &h, None).unwrap();

    // The analyses, and an alias of one's item, which reads with them as one file.
    let decoding = block(&all, "Decoding", 0);
    let (got, problems) = analyses(&around(".1", &decoding), &inc, &h);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(got.len(), 3);
    let alias = format!("{decoding}\n{}", block(&all, "Decoded items", 0));
    let got = resolve(&around(".1", &alias), &inc, &h, None).unwrap();
    assert_eq!(got.pending.len(), 1);
    assert_eq!(got.pending[0].1.id, "session-50");

    // An overlay, of two channels in amps the examples' recording is given.
    let currents = ["I (verge)", "I (stock)"];
    let amps = currents
        .iter()
        .fold(h.clone(), |h, name| common::with_analog(h, name, "A"));
    let overlaid = around(".2", &block(&all, "Overlays", 0));
    let (got, problems) = overlays(&overlaid, &amps);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].scale, OverlayScale::Shared);
    let channels: Vec<&str> = got[0].traces.iter().map(|t| t.channel.as_str()).collect();
    assert_eq!(channels, currents);
    resolve(&overlaid, &inc, &amps, None).unwrap();

    // Two persistence views, one on the analyses above: its role is left to their decoders.
    let viewed = around(
        ".3",
        &format!("{decoding}\n{}", block(&all, "Persistence", 0)),
    );
    let (got, problems) = persistences(&viewed, &inc, &amps);
    assert_eq!(problems, Vec::<String>::new());
    let ids: Vec<&str> = got.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["swdio-eye", "supply-per-read"]);
    assert_eq!(got[1].scale, Some(OverlayScale::Shared));
    resolve(&viewed, &inc, &amps, None).unwrap();

    // Values, on an alias of a session the generator's file here doesn't hold: the test gives one.
    let session = format!(
        "{generated}{{\"id\": \"session/377858886\", \"kind\": \"session\", \"start\": 377858886, \
         \"end\": 377900000}}\n"
    );
    let with_session = [Included {
        name: "rec.wire_swd.jsonl",
        text: &session,
    }];
    let got = resolve(
        &around("", &block(&all, "Values", 0)),
        &with_session,
        &h,
        None,
    )
    .unwrap();
    let values = got.annotations[0].values.as_ref().unwrap();
    assert_eq!(values["read_data"], "37.5 MHz");
}
