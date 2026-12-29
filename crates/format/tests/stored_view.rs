//! The stored view (ANNOTATIONS.md, "The stored view"): the hand-written file's `[view]` table,
//! held to the recording, and refused by the check where it doesn't hold; and a writer's, written
//! into the bundle it generates.

use std::collections::BTreeMap;

use escapement_tickwave_format::annotations::{Colour, Included, View, resolve, view};
use escapement_tickwave_format::decode::{Footer, from_memory};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Header, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Bundle, Finish, WriteError, WriteOptions, Writer};

mod common;

const ID: &str = "blake3:00ff000000000000000000000000000000000000000000000000000000000000";

/// A recording of 1 ms at 1 ns a tick: TCKC and TMSC.
fn header() -> Header {
    common::header(1_000_000, ["TCKC", "TMSC"], ID)
}

fn hand(view_table: &str) -> String {
    format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{ID}\"\n\n[view]\n{view_table}\n"
    )
}

#[test]
fn a_view_reads_its_channels_span_and_colour_in_ticks() {
    let got = view(
        &hand(
            "channels = [\"TMSC\", \"TCKC\"]\nstart = \"0.25 ms\"\nend = 750000\ncolour = [\"#D9480F\", \"#ff8a50\"]",
        ),
        &header(),
    );
    assert_eq!(
        got,
        Ok(Some(
            View::default()
                .with_channels(Some(vec!["TMSC".into(), "TCKC".into()]))
                .with_start(Some(250_000))
                .with_end(Some(750_000))
                .with_colour(Some(Colour {
                    day: "#d9480f".into(),
                    night: "#ff8a50".into()
                }))
        ))
    );
    // Each field may be left out; so may the table.
    assert_eq!(
        view(&hand("colour = \"#112233\""), &header())
            .unwrap()
            .unwrap()
            .channels,
        None
    );
    assert_eq!(
        view(
            &format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{ID}\"\n"),
            &header()
        ),
        Ok(None)
    );
}

/// Errors that are expected and decoders that are hidden need version 1.4: a file of an earlier one
/// that lists some is refused, as a reader of that version refuses it.
#[test]
fn a_view_reads_the_errors_expected_and_the_decoders_hidden() {
    let lists = "expected = [\"No answer from 0x50\"]\nexpected_kinds = [\"i2c/no-answer\"]\n\
                 hidden_decoders = [\"spi\"]";
    let later = |table: &str| hand(table).replace("annotations/1", "annotations/1.4");
    let stored = View::default()
        .with_expected(vec!["No answer from 0x50".into()])
        .with_expected_kinds(vec![("i2c".into(), "no-answer".into())])
        .with_hidden_decoders(vec!["spi".into()]);
    assert_eq!(view(&later(lists), &header()), Ok(Some(stored)));
    assert!(resolve(&later(lists), &[], &header(), None).is_ok());
    let early = hand(lists).replace("annotations/1", "annotations/1.3");
    for problems in [
        view(&early, &header()).unwrap_err(),
        resolve(&early, &[], &header(), None).unwrap_err(),
    ] {
        let says = "view: expected needs format \"tickwave-annotations/1.4\"";
        assert_eq!(problems, [says]);
    }
    let early = hand("hidden_decoders = []").replace("annotations/1", "annotations/1.3");
    let says = "view: hidden_decoders needs format \"tickwave-annotations/1.4\"";
    assert_eq!(view(&early, &header()), Err(vec![says.to_owned()]));
    let many = format!("expected = [{}]", "\"x\",".repeat(65));
    for (table, says) in [
        ("expected = \"no\"", "view: expected is a list of texts"),
        ("expected = [3]", "view: expected is a list of texts"),
        (
            "zoom = 2",
            "view: unknown field \"zoom\"; a view takes channels, start, end, colour, expected, \
             expected_kinds and hidden_decoders",
        ),
        ("expected = [\"\"]", "view: expected: one says nothing"),
        (many.as_str(), "view: expected lists 65, more than 64"),
        (
            "expected_kinds = [\"nack\"]",
            "view: expected_kinds: \"nack\" is not <analysis>/<kind>",
        ),
        (
            "expected_kinds = [\"SCL:rise\"]",
            "view: expected_kinds: \"SCL:rise\" is not <analysis>/<kind>",
        ),
        (
            "hidden_decoders = [\"i2c/no-answer\"]",
            "view: hidden_decoders: an id holds no whitespace, '/' or '\\'",
        ),
    ] {
        assert_eq!(view(&later(table), &header()), Err(vec![says.to_owned()]));
    }
}

#[test]
fn a_view_recognises_derived_channel_names() {
    let header = Footer::parse_file(include_bytes!("../../../web/fixtures/energy.tickwave"))
        .unwrap()
        .header;
    let hand = |list: &str| {
        format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{}\"\n\n[view]\nchannels = {list}\n",
            header.content_id,
        )
    };
    for (list, names) in [
        (r#"["P", "V", "I"]"#, &["P", "V", "I"][..]),
        (r#"["P"]"#, &["P"][..]),
    ] {
        let stored = view(&hand(list), &header).unwrap().unwrap();
        assert_eq!(stored.channels.unwrap(), names);
        assert!(resolve(&hand(list), &[], &header, None).is_ok());
    }
    for (list, problem) in [
        (r#"["P", "P"]"#, r#"view: channel "P" is listed twice"#),
        (r#"["P", "missing"]"#, r#"view: no channel "missing""#),
    ] {
        let problems = resolve(&hand(list), &[], &header, None).unwrap_err();
        assert!(problems.iter().any(|message| message == problem));
    }
}

#[test]
fn a_view_that_doesnt_hold_is_refused_saying_why() {
    for (table, says) in [
        ("channels = [\"TDO\"]", "view: no channel \"TDO\""),
        (
            "channels = [\"TCKC\", \"TCKC\"]",
            "view: channel \"TCKC\" is listed twice",
        ),
        ("channels = []", "view: channels lists none"),
        ("channels = \"TCKC\"", "view: channels is a list of names"),
        (
            "start = 600000\nend = 500000",
            "view: ends before it starts",
        ),
        (
            "start = 500000\nend = 500000",
            "view: ends before it starts",
        ),
        (
            "end = 1000001",
            "view: ticks 0 to 1000001 fall outside the capture, 0..1000000",
        ),
        (
            "start = -1",
            "view: ticks -1 to 1000000 fall outside the capture",
        ),
        (
            "start = 1000000",
            "view: ticks 1000000 to 1000000 fall outside the capture",
        ),
        ("start = \"12 minutes\"", "view: start:"),
        ("colour = \"orange\"", "view: colour is \"#rrggbb\""),
        (
            "colour = [\"#000000\", \"#fff\"]",
            "view: colour: each of a pair",
        ),
        ("zoom = 2", "view: unknown field \"zoom\""),
    ] {
        let problems = view(&hand(table), &header()).unwrap_err();
        assert!(
            problems.iter().any(|p| p.starts_with(says)),
            "{table}: {problems:?}"
        );
        // The check refuses the sidecar for it.
        let refused = resolve(&hand(table), &[], &header(), None).unwrap_err();
        assert!(
            refused.iter().any(|p| p.starts_with(says)),
            "{table}: {refused:?}"
        );
    }
    // At the capture's ends, fine.
    assert!(view(&hand("start = 0\nend = 1000000"), &header()).is_ok());
    assert!(resolve(&hand("start = 0\nend = 1000000"), &[], &header(), None).is_ok());
}

/// A writer's recording of D and V, 10 ticks long, with a marker from `verge` where `marked`,
/// finished with `finish`: its header and its bundle's files, or the writer's refusal.
fn written(marked: bool, finish: Finish) -> Result<(Header, BTreeMap<String, String>), WriteError> {
    let channel = |name: &str, data| {
        DeclaredChannel::new(name.into(), data).with_source_name(name.to_lowercase())
    };
    let d = Declaration::new(
        Ratio::ONE,
        vec![
            channel("D", DeclaredKind::digital(false)),
            channel(
                "V",
                DeclaredKind::analog("V".into(), Ratio::ONE, AnalogCoding::F32),
            ),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("t".into()),
            Ratio::ONE,
        )],
    )
    .with_overview_shift(10);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    let mut file = w.take_output();
    w.run(1, 0, 0).unwrap();
    for k in 0..10 {
        w.sample(1, k as f32).unwrap();
    }
    w.edge(0, 4).unwrap();
    if marked {
        let serde_json::Value::Object(m) = serde_json::json!({"id": "m/1", "start": 2}) else {
            unreachable!()
        };
        w.annotation("verge", m).unwrap();
    }
    let finished = w.finish(10, &[10], finish)?;
    file.extend(finished.tail);
    let files = Footer::parse_file(&file)
        .unwrap()
        .read_sidecar(from_memory(&file))
        .unwrap()
        .map(|s| s.files)
        .unwrap_or_default();
    Ok((finished.header, files))
}

/// `files`' hand-written file checked as `annotations check` checks it, and its view.
fn checked(header: &Header, files: &BTreeMap<String, String>) -> Option<View> {
    let (hand, _) = files.iter().find(|(n, _)| n.ends_with(".toml")).unwrap();
    let included: Vec<Included<'_>> = files
        .iter()
        .filter(|(n, _)| n.ends_with(".jsonl"))
        .map(|(name, text)| Included { name, text })
        .collect();
    resolve(&files[hand], &included, header, None).unwrap();
    view(&files[hand], header).unwrap()
}

#[test]
fn a_writers_view_reads_back_from_the_bundle_it_generates() {
    let stored = View::default()
        .with_channels(Some(vec!["V".into(), "D".into()]))
        .with_start(Some(2))
        .with_end(Some(8))
        .with_colour(Some(Colour {
            day: "#d9480f".into(),
            night: "#ff8a50".into(),
        }));
    for (marked, bundle, stem) in [
        (true, Some(Bundle::generated("rec".into())), "rec"),
        // With no annotation the bundle is the hand-written file alone, named after the default
        // stem where none is given.
        (false, Some(Bundle::generated("rec".into())), "rec"),
        (false, None, "recording"),
    ] {
        let expecting = (stored.clone())
            .with_expected(vec!["It said \"no\"".into(), "a/b".into()])
            .with_expected_kinds(vec![("i2c".into(), "no-answer".into())]);
        let hiding = stored.clone().with_hidden_decoders(vec!["i2c".into()]);
        for v in [stored.clone(), expecting, hiding, View::default()] {
            let finish = Finish::default()
                .with_bundle(bundle.clone())
                .with_view(Some(v.clone()));
            let (header, files) = written(marked, finish).unwrap();
            let at = format!("marked {marked}, {bundle:?}, {v:?}");
            let names: Vec<&str> = files.keys().map(String::as_str).collect();
            let hand = format!("{stem}.annotations.toml");
            let jsonl = format!("{stem}.verge.jsonl");
            let want: Vec<&str> = match marked {
                true => vec![&hand, &jsonl],
                false => vec![&hand],
            };
            assert_eq!(names, want, "{at}");
            assert_eq!(checked(&header, &files), Some(v), "{at}");
        }
    }
}

#[test]
fn a_bundle_given_no_view_holds_no_view_table() {
    let finish = Finish::default().with_bundle(Some(Bundle::generated("rec".into())));
    let (header, files) = written(true, finish).unwrap();
    assert!(!files["rec.annotations.toml"].contains("[view]"));
    assert_eq!(checked(&header, &files), None);
    // Nor, with no annotation, a bundle.
    let finish = Finish::default().with_bundle(Some(Bundle::generated("rec".into())));
    assert!(written(false, finish).unwrap().1.is_empty());
}

#[test]
fn a_view_the_check_would_refuse_is_refused_with_its_problems() {
    let (header, files) = written(
        true,
        Finish::default().with_bundle(Some(Bundle::generated("rec".into()))),
    )
    .unwrap();
    for (table, says, v) in [
        (
            "channels = [\"D\", \"X\"]",
            "view: no channel \"X\"",
            View::default().with_channels(Some(vec!["D".into(), "X".into()])),
        ),
        (
            "start = 8\nend = 2",
            "view: ends before it starts",
            View::default().with_start(Some(8)).with_end(Some(2)),
        ),
        (
            "colour = [\"#d9480f\", \"orange\"]",
            "view: colour: each of a pair",
            View::default().with_colour(Some(Colour {
                day: "#d9480f".into(),
                night: "orange".into(),
            })),
        ),
    ] {
        // The same recording's sidecar with the table, as `annotations check` reads it.
        let hand = format!("{}\n[view]\n{table}\n", files["rec.annotations.toml"]);
        let included = [Included {
            name: "rec.verge.jsonl",
            text: &files["rec.verge.jsonl"],
        }];
        let problems = resolve(&hand, &included, &header, None).unwrap_err();
        assert_eq!(problems.len(), 1, "{table}: {problems:?}");
        assert!(problems[0].starts_with(says), "{table}: {problems:?}");
        let finish = Finish::default()
            .with_bundle(Some(Bundle::generated("rec".into())))
            .with_view(Some(v));
        let refused = written(true, finish).unwrap_err();
        assert_eq!(
            refused.to_string(),
            format!("the annotation bundle: {}", problems.join("; ")),
            "{table}"
        );
    }
}

#[test]
fn a_view_given_with_files_to_bundle_is_refused() {
    let files = BTreeMap::from([(
        "a.annotations.toml".to_string(),
        "format = \"tickwave-annotations/1\"\n".to_string(),
    )]);
    let finish = Finish::default()
        .with_bundle(Some(Bundle::Files(files)))
        .with_view(Some(View::default()));
    let refused = written(false, finish).unwrap_err();
    assert!(
        matches!(&refused, WriteError::Bundle(why) if why.starts_with("a view given with files")),
        "{refused}"
    );
}
