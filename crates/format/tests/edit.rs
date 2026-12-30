use escapement_tickwave_format::annotations::{
    self, Analysis, Included, analyses, recipe_text, resolve,
};
use escapement_tickwave_format::edit::{Fields, Op, edit, edit_json, fields};
use escapement_tickwave_format::header::{
    ChannelHeader, ChannelKind, Header, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;

const ID: &str = "blake3:00ff000000000000000000000000000000000000000000000000000000000000";

// A hand-written file in five pieces, split by hand where each table's text starts: the comment
// and blank lines above a header are that table's. Comments, odd spacing, a quoted header, `values`
// inline and as a table of its own, and a comment closing the file.
const HEAD: &str = r#"# The hand-written annotations for rec.tickwave.
format = "tickwave-annotations/1"
recording   =   'rec.tickwave'   # checked against the file name
recording_id = "blake3:00ff000000000000000000000000000000000000000000000000000000000000"
include = [ "rec.wire_swd.jsonl" ]
"#;
const A: &str = r#"
# Spans the page cites.

[[annotation]]
id = "read-ack-check"
start = "317.858 us"
end = "317.95 us"
channels = ["SWCLK", "SWDIO"]
label = "The 12-cycle period"   # shown in the inset
kind = "period"
measure = { channel = "SWCLK", what = "rate" }
"#;
const B: &str = r#"
# A name for the decoder's find.
[[annotation]]
  id="first-misread"
  ref = 'wire_swd/misread/412000'
  label = "Misreads at 25 MHz"
  values = { asked = "25 MHz" }
"#;
const C: &str = r#"
[[ annotation ]]
id = "stretch"
start = 500
kind = "stall"

[annotation.values]
stretched = "3 us"
"#;
const TAIL: &str = "\n# Kept at the end of the file.\n";

fn fixture() -> String {
    [HEAD, A, B, C, TAIL].concat()
}

#[test]
fn read_fields_then_replace_keeps_how_the_annotation_is_written() {
    let original = fixture();
    let entries = fields(&original).unwrap();
    assert_eq!(
        entries[0],
        serde_json::from_str::<Fields>(A_FIELDS).unwrap()
    );
    assert_eq!(
        entries[1],
        serde_json::from_str::<Fields>(B_FIELDS).unwrap()
    );
    assert_eq!(
        entries[2],
        serde_json::from_str::<Fields>(C_FIELDS).unwrap()
    );
    let mut alias = entries[1].clone();
    alias.label = Some("Changed label".into());
    assert_eq!(
        edit(
            &original,
            &Op::Replace {
                index: 1,
                fields: alias
            }
        )
        .unwrap(),
        original.replace("Misreads at 25 MHz", "Changed label")
    );
    assert!(fields("annotation = [{ id = 'a', start = 1 }]").is_err());
}

/// The fields each fixture table holds now, as the page would send them.
const A_FIELDS: &str = r#"{"id": "read-ack-check", "start": "317.858 us", "end": "317.95 us",
    "channels": ["SWCLK", "SWDIO"], "label": "The 12-cycle period", "kind": "period",
    "measure": {"channel": "SWCLK", "what": "rate"}}"#;
const B_FIELDS: &str = r#"{"id": "first-misread", "ref": "wire_swd/misread/412000",
    "label": "Misreads at 25 MHz", "values": {"asked": "25 MHz"}}"#;
const C_FIELDS: &str =
    r#"{"id": "stretch", "start": 500, "kind": "stall", "values": {"stretched": "3 us"}}"#;

const GENERATED: &str = r#"{"format": "tickwave-annotations/1", "source": "wire_swd", "recording_id": "blake3:00ff000000000000000000000000000000000000000000000000000000000000"}
{"id": "misread/412000", "kind": "misread", "start": 412000, "end": 412900, "channels": ["SWDIO"]}
"#;

fn header() -> Header {
    let digital = |name: &str| ChannelHeader {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        data: ChannelKind::Digital {
            initial: true,
            end: 1_000_000,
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
        length: 1_000_000,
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

/// The ids of `text`'s annotations once resolved, with each one's `values`, so an edit is known
/// to leave a sidecar that still checks, with every table's keys where they belong.
fn resolved(text: &str) -> Vec<(String, Option<String>)> {
    let included = [Included {
        name: "rec.wire_swd.jsonl",
        text: GENERATED,
    }];
    resolve(text, &included, &header(), Some("rec.tickwave"))
        .unwrap_or_else(|problems| panic!("{problems:?}\n{text}"))
        .annotations
        .into_iter()
        .filter(|a| a.source.is_none())
        .map(|a| (a.id, a.values.map(|v| format!("{v:?}"))))
        .collect()
}

fn ok(text: &str, op: &str) -> String {
    edit_json(text, op).unwrap_or_else(|e| panic!("{op}: {e}"))
}

fn refused(text: &str, op: &str) -> String {
    match edit_json(text, op) {
        Ok(out) => panic!("{op} was applied:\n{out}"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn start_then_insert_lays_out_a_new_file_as_the_spec_does() {
    let text = ok(
        "",
        &format!(r#"{{"op": "start", "recording": "rec.tickwave", "recording_id": "{ID}"}}"#),
    );
    assert_eq!(
        text,
        format!(
            "format = \"tickwave-annotations/1\"\nrecording = \"rec.tickwave\"\nrecording_id = \
             \"{ID}\"\n"
        )
    );
    // Fields in another order than the one written, a time as text and one as ticks.
    let text = ok(
        &text,
        r#"{"op": "insert", "index": 0, "fields": {"measure": {"channel": "SWCLK", "what": "rate"},
            "kind": "period", "end": 317950, "label": "The 12-cycle period", "start": "317.858 us",
            "channels": ["SWCLK", "SWDIO"], "id": "read-ack-check", "text": "Two\nlines",
            "paint": "probe"}}"#,
    );
    let text = ok(
        &text,
        r#"{"op": "insert", "index": 1, "fields": {"ref": "wire_swd/misread/412000",
            "id": "first-misread", "label": "NXP's firmware misreads at 25 MHz"}}"#,
    );
    assert_eq!(
        text,
        format!(
            r#"format = "tickwave-annotations/1"
recording = "rec.tickwave"
recording_id = "{ID}"

[[annotation]]
id = "read-ack-check"
start = "317.858 us"
end = 317950
channels = ["SWCLK", "SWDIO"]
label = "The 12-cycle period"
kind = "period"
text = """
Two
lines"""
paint = "probe"
measure = {{ channel = "SWCLK", what = "rate" }}

[[annotation]]
id = "first-misread"
ref = "wire_swd/misread/412000"
label = "NXP's firmware misreads at 25 MHz"
"#
        )
    );
}

#[test]
fn start_refuses_a_file_that_has_text() {
    let op = format!(r#"{{"op": "start", "recording": "rec.tickwave", "recording_id": "{ID}"}}"#);
    assert_eq!(
        refused(&fixture(), &op),
        "start makes a new file, and this one is not empty"
    );
    assert!(ok(" \n", &op).starts_with("format = "));
}

const NEW: &str = "\n[[annotation]]\nid = \"new\"\nstart = 10\n";
const INSERT: &str = r#"{"op": "insert", "index": INDEX, "fields": {"id": "new", "start": 10}}"#;

#[test]
fn insert_puts_a_table_between_the_others_and_leaves_them_alone() {
    let text = fixture();
    let at = |i: usize| ok(&text, &INSERT.replace("INDEX", &i.to_string()));
    assert_eq!(at(0), [HEAD, NEW, A, B, C, TAIL].concat());
    assert_eq!(at(1), [HEAD, A, NEW, B, C, TAIL].concat());
    assert_eq!(at(2), [HEAD, A, B, NEW, C, TAIL].concat());
    // After the last table's own `[annotation.values]`, which stays with it, and before the
    // comment that closes the file.
    assert_eq!(at(3), [HEAD, A, B, C, NEW, TAIL].concat());
    let ids = resolved(&at(3));
    assert_eq!(ids[2].1.as_deref(), Some(r#"{"stretched": "3 us"}"#));
    assert_eq!(ids[3], ("new".into(), None));
}

#[test]
fn replace_with_a_tables_own_fields_changes_nothing() {
    let text = fixture();
    for (i, fields) in [A_FIELDS, B_FIELDS, C_FIELDS].into_iter().enumerate() {
        let op = format!(r#"{{"op": "replace", "index": {i}, "fields": {fields}}}"#);
        assert_eq!(ok(&text, &op), text, "{op}");
    }
}

#[test]
fn replace_sets_removes_and_adds_fields_in_place() {
    let text = fixture();
    // The label changes and keeps its comment; kind and measure go with their lines; text is
    // new and goes after label; the times change type and keep their places.
    let out = ok(
        &text,
        r#"{"op": "replace", "index": 0, "fields": {"id": "read-ack-check", "start": 317858,
            "end": "317.96 us", "channels": ["SWCLK", "SWDIO"], "label": "The read's check",
            "text": "Twelve cycles"}}"#,
    );
    let a = r#"
# Spans the page cites.

[[annotation]]
id = "read-ack-check"
start = 317858
end = "317.96 us"
channels = ["SWCLK", "SWDIO"]
label = "The read's check"   # shown in the inset
text = "Twelve cycles"
"#;
    assert_eq!(out, [HEAD, a, B, C, TAIL].concat());
    // A new kind goes after label, before the values; the indented keys keep their indent.
    let out = ok(
        &text,
        r#"{"op": "replace", "index": 1, "fields": {"id": "first-misread",
            "ref": "wire_swd/misread/412000", "label": "Misreads at 25 MHz", "kind": "misread",
            "values": {"asked": "25 MHz"}}}"#,
    );
    let b = r#"
# A name for the decoder's find.
[[annotation]]
  id="first-misread"
  ref = 'wire_swd/misread/412000'
  label = "Misreads at 25 MHz"
kind = "misread"
  values = { asked = "25 MHz" }
"#;
    assert_eq!(out, [HEAD, A, b, C, TAIL].concat());
    // A new end goes after start, and the table's own `[annotation.values]` stays under it.
    let out = ok(
        &text,
        r#"{"op": "replace", "index": 2, "fields": {"id": "stretch", "start": 500, "end": 600,
            "kind": "stall", "values": {"stretched": "3 us"}}}"#,
    );
    let c = r#"
[[ annotation ]]
id = "stretch"
start = 500
end = 600
kind = "stall"

[annotation.values]
stretched = "3 us"
"#;
    assert_eq!(out, [HEAD, A, B, c, TAIL].concat());
    assert_eq!(
        resolved(&out)[2],
        ("stretch".into(), Some(r#"{"stretched": "3 us"}"#.into()))
    );
}

/// What a later version adds to a `measure` is left out of the fields read, and the change that takes
/// them to others leaves it in the file.
#[test]
fn fields_read_past_what_a_later_version_adds_to_a_measure() {
    let measure = |text: &str| {
        let table = format!("[[annotation]]\nid = \"a\"\nmeasure = {text}\n");
        fields(&table).unwrap()[0].measure.clone().unwrap()
    };
    let m = measure("{ channel = \"CLK\", what = \"rate\", edge = \"fall\", over = [1, 2] }");
    assert_eq!((m.channel.as_str(), m.what.as_str()), ("CLK", "rate"));
    let m = measure("{ what = \"ripple\", of = \"CLK\" }");
    assert_eq!((m.channel.as_str(), m.what.as_str()), ("", "ripple"));
    assert!(fields("[[annotation]]\nid = \"a\"\nmeasure = { channel = \"CLK\" }\n").is_err());
}

#[test]
fn changes_name_the_fields_a_form_changed_and_no_other() {
    let read = |json: &str| serde_json::from_str::<Fields>(json).unwrap();
    let was = r#"{"id": "a", "start": 5, "end": "6 us", "channels": ["B", "A"], "label": "",
        "kind": "k", "measure": {"channel": "A", "what": "jitter"}}"#;
    for (now, set, remove) in [
        (was, "{}", &[][..]),
        // As a form gives them back: an empty text as none, the channels in their own order.
        (
            r#"{"id": "a", "start": 5, "end": "6 us", "channels": ["A", "B"], "kind": "k", "text": "",
                "measure": {"channel": "A", "what": "jitter"}}"#,
            "{}",
            &[],
        ),
        (
            r#"{"id": "b", "start": "5 ns", "channels": ["A"], "label": "l", "text": "t", "paint": "p",
                "measure": {"channel": "A", "what": "rate"}}"#,
            r#"{"id": "b", "start": "5 ns", "channels": ["A"], "label": "l", "text": "t", "paint": "p",
                "measure": {"channel": "A", "what": "rate"}}"#,
            &["kind", "end"],
        ),
        (
            r#"{"id": "a", "ref": "gen/read", "kind": "k", "values": {"asked": "5 MHz"}}"#,
            r#"{"ref": "gen/read", "values": {"asked": "5 MHz"}}"#,
            &["channels", "start", "end", "measure"],
        ),
    ] {
        let (given, gone) = read(now).changes_from(&read(was));
        assert_eq!(given, read(set), "{now}");
        assert_eq!(gone, remove, "{now}");
    }
    let empty = read(r#"{"channels": [], "values": {}}"#);
    assert_eq!(empty.changes_from(&read("{}")), Default::default());
    let gone = read("{}").changes_from(&read(r#"{"values": {"asked": "5 MHz"}}"#));
    assert_eq!(gone, (Fields::default(), vec!["values".into()]));
}

/// A file of a later minor version, with a `measure` and keys this one doesn't know, and values
/// that a form would write otherwise or leave out: a change touches the fields it names alone.
#[test]
fn change_sets_and_removes_the_fields_it_names_and_no_other() {
    let table = r#"
[[annotation]]
ref = "wire_swd/misread/412000"
id = "later"
channels = [ "SWDIO",
  "SWCLK" ]   # the data line first
label = "old"
kind = ""
text = ""     # no caption
measure = { what = "jitter", channel = "SWCLK", over = 0.50 }
confidence = 0.90
"#;
    let text = [HEAD, table, C, TAIL].concat();
    let change = |fields: &str, remove: &str| {
        let op =
            format!(r#"{{"op": "change", "index": 0, "fields": {fields}, "remove": {remove}}}"#);
        ok(&text, &op)
    };
    assert_eq!(change("{}", "[]"), text);
    assert_eq!(
        change(r#"{"label": "new"}"#, "[]"),
        text.replace("\"old\"", "\"new\"")
    );
    assert_eq!(
        change("{}", r#"["text"]"#),
        text.replace("text = \"\"     # no caption\n", "")
    );
    assert_eq!(
        change(
            r#"{"id": "now", "measure": {"channel": "SWDIO", "what": "rate"}}"#,
            r#"["kind", "channels"]"#
        ),
        [
            HEAD,
            r#"
[[annotation]]
ref = "wire_swd/misread/412000"
id = "now"
label = "old"
text = ""     # no caption
measure = { what = "rate", channel = "SWDIO" }
confidence = 0.90
"#,
            C,
            TAIL
        ]
        .concat()
    );
}

#[test]
fn a_measure_written_as_dotted_keys_or_a_table_stays_until_it_changes() {
    let head = "format = 'x'\n\n[[annotation]]\nid = \"a\"\n";
    let dotted =
        format!("{head}measure.channel = \"SWCLK\"\nmeasure.what = \"rate\"\nlabel = \"l\"\n");
    let table = format!(
        "{head}label = \"l\"\n\n[annotation.measure]\nchannel = \"SWCLK\"\nwhat = \"rate\"\n"
    );
    let measure = |what: &str| {
        format!(
            r#"{{"op": "replace", "index": 0, "fields": {{"id": "a", "label": "l",
                "measure": {{"what": "{what}", "channel": "SWCLK"}}}}}}"#
        )
    };
    assert_eq!(ok(&dotted, &measure("rate")), dotted);
    assert_eq!(ok(&table, &measure("rate")), table);
    assert_eq!(
        ok(&dotted, &measure("period")),
        format!("{head}measure = {{ channel = \"SWCLK\", what = \"period\" }}\nlabel = \"l\"\n")
    );
    assert_eq!(
        ok(&table, &measure("period")),
        format!("{head}label = \"l\"\nmeasure = {{ channel = \"SWCLK\", what = \"period\" }}\n")
    );
}

/// A figure that changes leaves the others in the file's order, and one that is new goes after them.
#[test]
fn a_notes_figures_are_set_and_taken_out_without_reordering_the_rest() {
    let head = "format = 'x'\n\n[[annotation]]\nid = \"a\"\n";
    let line = |values: &str| format!("{head}values = {values}   # as asked\nconfidence = 0.90\n");
    let was = line(r#"{ read="37.5 MHz", asked = "50 MHz" }"#);
    let under = format!("{head}\n[annotation.values]\nread = \"37.5 MHz\"\nasked = \"50 MHz\"\n");
    let change = |text: &str, fields: &str, remove: &str| {
        let op = r#"{"op": "change", "index": 0, "fields": FIELDS, "remove": REMOVE}"#;
        ok(
            text,
            &op.replace("FIELDS", fields).replace("REMOVE", remove),
        )
    };
    let same = r#"{"values": {"asked": "50 MHz", "read": "37.5 MHz"}}"#;
    assert_eq!(change(&was, same, "[]"), was);
    assert_eq!(change(&under, same, "[]"), under);
    let more = r#"{"values": {"asked": "25 MHz", "bits": "8", "read": "37.5 MHz"}}"#;
    let now = r#"{ read = "37.5 MHz", asked = "25 MHz", bits = "8" }"#;
    assert_eq!(change(&was, more, "[]"), line(now));
    assert_eq!(
        change(&under, more, "[]"),
        format!("{head}values = {now}\n")
    );
    let none = format!("{head}confidence = 0.90\n");
    assert_eq!(change(&was, "{}", r#"["values"]"#), none);
    assert_eq!(change(&under, "{}", r#"["values"]"#), head);
    assert_eq!(
        change(&none, r#"{"values": {"asked": "50 MHz"}}"#, "[]"),
        format!("{head}values = {{ asked = \"50 MHz\" }}\nconfidence = 0.90\n")
    );
}

#[test]
fn remove_takes_the_table_with_the_lines_above_it_and_the_tables_under_it() {
    let text = fixture();
    let remove = |i: usize| ok(&text, &format!(r#"{{"op": "remove", "index": {i}}}"#));
    assert_eq!(remove(0), [HEAD, B, C, TAIL].concat());
    assert_eq!(remove(1), [HEAD, A, C, TAIL].concat());
    assert_eq!(remove(2), [HEAD, A, B, TAIL].concat());
    let one = ok(&remove(2), r#"{"op": "remove", "index": 1}"#);
    assert_eq!(
        ok(&one, r#"{"op": "remove", "index": 0}"#),
        [HEAD, TAIL].concat()
    );
}

#[test]
fn move_carries_a_table_whole() {
    let text = fixture();
    let mv = |from: usize, to: usize| {
        ok(
            &text,
            &format!(r#"{{"op": "move", "from": {from}, "to": {to}}}"#),
        )
    };
    assert_eq!(mv(0, 1), [HEAD, B, A, C, TAIL].concat());
    assert_eq!(mv(1, 0), [HEAD, B, A, C, TAIL].concat());
    assert_eq!(mv(0, 2), [HEAD, B, C, A, TAIL].concat());
    assert_eq!(mv(2, 0), [HEAD, C, A, B, TAIL].concat());
    assert_eq!(mv(1, 2), [HEAD, A, C, B, TAIL].concat());
    assert_eq!(mv(1, 1), text);
    // `[annotation.values]` moved with its table: the table now before it doesn't take it.
    let ids = resolved(&mv(2, 0));
    assert_eq!(
        ids[0],
        ("stretch".into(), Some(r#"{"stretched": "3 us"}"#.into()))
    );
    assert_eq!(ids[2].0, "first-misread");
    assert_eq!(ids[2].1.as_deref(), Some(r#"{"asked": "25 MHz"}"#));
}

#[test]
fn a_crlf_file_keeps_its_line_ends() {
    let crlf = |s: &str| s.replace('\n', "\r\n");
    let text = crlf(&fixture());
    assert_eq!(
        ok(&text, &INSERT.replace("INDEX", "3")),
        crlf(&[HEAD, A, B, C, NEW, TAIL].concat())
    );
    let out = ok(
        &text,
        r#"{"op": "replace", "index": 2, "fields": {"id": "stretch", "start": 500,
            "values": {"stretched": "3 us"}}}"#,
    );
    let c = "\n[[ annotation ]]\nid = \"stretch\"\nstart = 500\n\n[annotation.values]\nstretched = \"3 us\"\n";
    assert_eq!(out, crlf(&[HEAD, A, B, c, TAIL].concat()));
    assert_eq!(
        ok(&text, r#"{"op": "move", "from": 2, "to": 0}"#),
        crlf(&[HEAD, C, A, B, TAIL].concat())
    );
}

/// A text over several lines reads as it was typed in a file of either line end, a view's or a
/// writer's; and a file that has both keeps every line it had.
#[test]
fn a_text_over_several_lines_reads_as_typed_in_a_crlf_file() {
    let op = r#"{"op": "insert", "index": 0, "fields": {"id": "n", "start": 1, "label": "l", "text": "one\ntwo"}}"#;
    let texts = |file: &str| -> Vec<Option<String>> {
        let read = fields(file).unwrap();
        read.iter().map(|f| f.text.clone()).collect()
    };
    let file = ok(HEAD, op);
    let crlf = ok(&HEAD.replace('\n', "\r\n"), op);
    assert_eq!(crlf, file.replace('\n', "\r\n"));
    assert_eq!(texts(&crlf), [Some("one\ntwo".to_owned())]);
    let included = [Included {
        name: "rec.wire_swd.jsonl",
        text: GENERATED,
    }];
    let resolved = resolve(&crlf, &included, &header(), None).unwrap();
    let note = resolved.annotations.iter().find(|a| a.id == "n").unwrap();
    assert_eq!(note.text.as_deref(), Some("one\ntwo"));
    let same = r#"{"op": "change", "index": 0, "fields": {"text": "one\ntwo"}, "remove": []}"#;
    assert_eq!(ok(&crlf, same), crlf);

    let both = format!("{}{A}", HEAD.replace('\n', "\r\n"));
    assert!(ok(&both, op).starts_with(&HEAD.replace('\n', "\r\n")));
    assert!(ok(&both, op).ends_with(A));
}

#[test]
fn a_file_without_a_last_line_end_gains_one_where_a_table_follows() {
    let text = "format = 'x'\n\n[[annotation]]\nid = \"a\"";
    assert_eq!(
        ok(text, &INSERT.replace("INDEX", "1")),
        "format = 'x'\n\n[[annotation]]\nid = \"a\"\n\n[[annotation]]\nid = \"new\"\nstart = 10\n"
    );
    assert_eq!(
        ok(
            &format!("{text}\n{NEW}"),
            r#"{"op": "move", "from": 0, "to": 1}"#
        ),
        format!("format = 'x'\n{NEW}\n[[annotation]]\nid = \"a\"\n")
    );
    assert_eq!(
        ok(
            text,
            r#"{"op": "replace", "index": 0, "fields": {"id": "a", "start": 1}}"#
        ),
        "format = 'x'\n\n[[annotation]]\nid = \"a\"\nstart = 1\n"
    );
    assert_eq!(
        ok(text, r#"{"op": "remove", "index": 0}"#),
        "format = 'x'\n"
    );
    // A table first in the file gets no blank line above it.
    assert_eq!(
        ok("", &INSERT.replace("INDEX", "0")),
        "[[annotation]]\nid = \"new\"\nstart = 10\n"
    );
}

#[test]
fn an_index_out_of_range_is_refused() {
    let text = fixture();
    assert_eq!(
        refused(&text, &INSERT.replace("INDEX", "4")),
        "index 4 is out of range: the file has 3 annotations, so an insert takes 0 to 3"
    );
    for op in [
        r#"{"op": "replace", "index": 3, "fields": {}}"#,
        r#"{"op": "remove", "index": 3}"#,
        r#"{"op": "move", "from": 3, "to": 0}"#,
        r#"{"op": "move", "from": 0, "to": 3}"#,
    ] {
        assert_eq!(
            refused(&text, op),
            "index 3 is out of range: the file has 3 annotations",
            "{op}"
        );
    }
    assert_eq!(
        refused(HEAD, r#"{"op": "remove", "index": 0}"#),
        "index 0 is out of range: the file has 0 annotations"
    );
    let one = [HEAD, A].concat();
    assert_eq!(
        refused(&one, r#"{"op": "move", "from": 0, "to": 1}"#),
        "index 1 is out of range: the file has 1 annotation"
    );
}

#[test]
fn annotations_written_other_than_as_tables_are_refused() {
    let insert = INSERT.replace("INDEX", "0");
    let inline = format!("{HEAD}annotation = [{{ id = \"a\", start = 1 }}]\n");
    assert_eq!(
        refused(&inline, &insert),
        "`annotation` is an inline array, `annotation = [...]`; the editor edits \
         `[[annotation]]` tables only"
    );
    let not_tables = "`annotation` is not an array of `[[annotation]]` tables, which is what the \
                      editor edits";
    for text in [
        format!("{HEAD}\n[annotation]\nid = \"a\"\n"),
        format!("{HEAD}annotation = 3\n"),
        format!("{HEAD}annotation.id = \"a\"\n"),
    ] {
        assert_eq!(refused(&text, &insert), not_tables, "{text}");
    }
}

#[test]
fn a_parse_error_keeps_the_parsers_message() {
    let text = format!("{HEAD}\n[[annotation]]\nid = \n");
    let message = refused(&text, &INSERT.replace("INDEX", "0"));
    assert!(
        message.starts_with("TOML parse error at line 8, column 6"),
        "{message}"
    );
}

#[test]
fn an_edit_that_is_not_one_is_refused() {
    let text = fixture();
    for (op, wanted) in [
        (r#"{"op": "sort"}"#, "the edit: unknown variant `sort`"),
        (
            r#"{"op": "insert", "index": 0, "fields": {"confidence": 1}}"#,
            "the edit: unknown field `confidence`",
        ),
        (
            r#"{"op": "insert", "index": 0, "fields": {"start": 1.5}}"#,
            "the edit: invalid type: floating point `1.5`",
        ),
        (
            r#"{"op": "remove", "index": 0, "to": 1}"#,
            "the edit: unknown field `to`",
        ),
        (
            r#"{"op": "change", "index": 0, "fields": {}, "remove": ["confidence"]}"#,
            "the editor doesn't manage `confidence`",
        ),
    ] {
        let message = refused(&text, op);
        assert!(message.starts_with(wanted), "{op}: {message}");
    }
}

/// The roles and the stored view are edited in the TOML, not the editor: its edits of the
/// annotations around them leave their tables as they were, byte for byte.
#[test]
fn edits_leave_the_role_and_view_tables_alone() {
    const VIEW: &str = "\n[view]\nchannels = [\"SWDIO\"]   # the one that matters\ncolour = [\"#d9480f\", \"#ff8a50\"]\n";
    const ROLE: &str = "\n# Who drives.\n[[role]]\nname = \"neither\"\nlabel = \"neither drives\"\ndash = [2, 1]\n";
    const LAST: &str = "\n[[annotation]]\nid = \"last\"\nstart = 7\n";
    let text = format!("{HEAD}{VIEW}{A}{ROLE}{B}{LAST}");
    let keeps = |out: &str| {
        assert!(out.contains(VIEW.trim()), "{out}");
        assert!(out.contains(ROLE.trim()), "{out}");
    };
    for op in [
        r#"{"op": "insert", "index": 3, "fields": {"id": "new", "start": 1, "paint": "neither"}}"#,
        r#"{"op": "insert", "index": 0, "fields": {"id": "new", "start": 1}}"#,
        r#"{"op": "replace", "index": 1, "fields": {"id": "first-misread", "ref": "wire_swd/misread/412000", "paint": "neither"}}"#,
        r#"{"op": "remove", "index": 0}"#,
        r#"{"op": "remove", "index": 2}"#,
        r#"{"op": "move", "from": 0, "to": 2}"#,
        r#"{"op": "move", "from": 2, "to": 0}"#,
    ] {
        let out = edit_json(&text, op).unwrap_or_else(|e| panic!("{op}: {e}"));
        keeps(&out);
        // The annotations are still three or four, the role and view one each.
        assert_eq!(out.matches("[[role]]").count(), 1, "{op}");
        assert_eq!(out.matches("[view]").count(), 1, "{op}");
    }
}

/// HEAD naming format 1.1, as a file holding `[[decode]]` tables does.
fn head_1_1() -> String {
    HEAD.replace("\"tickwave-annotations/1\"", "\"tickwave-annotations/1.1\"")
}

fn decode_op(recipe: &str) -> String {
    serde_json::json!({"op": "decode", "recipe": recipe}).to_string()
}

const SWD_TABLE: &str = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
                         inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";

/// A file without tables gets a recipe's as ANNOTATIONS.md lays them out, before its first
/// annotation, and names format 1.1; every other byte stays.
#[test]
fn decode_puts_a_recipes_tables_before_the_annotations_and_names_1_1() {
    let recipe = format!(
        "{SWD_TABLE}\n[[decode]]\nid = \"adi\"\ndecoder = \"adiv5\"\nversion = 1\nlabel = \"ADIv5\"\n\
         inputs = {{ transfers = {{ analysis = \"swd\" }} }}\nsettings = {{ idr = [0x24770011], \
         pause = \"20 ms\", on = true }}\n"
    );
    let out = ok(&fixture(), &decode_op(&recipe));
    let tables = "\n[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
                  inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n\n[[decode]]\nid = \"adi\"\n\
                  decoder = \"adiv5\"\nversion = 1\nlabel = \"ADIv5\"\n\
                  inputs = { transfers = { analysis = \"swd\" } }\n\
                  settings = { idr = [611778577], on = true, pause = \"20 ms\" }\n";
    assert_eq!(out, [&head_1_1(), tables, A, B, C, TAIL].concat());
    assert_eq!(resolved(&out).len(), 3);
    // The same recipe again changes nothing.
    assert_eq!(ok(&out, &decode_op(&recipe)), out);
}

// Two tables as a reader might write them by hand: one with a comment above it, odd spacing and
// its inputs as a table of their own, and one after the first annotation, a setting in hex.
const D1: &str = r#"
# The wire.
[[decode]]
id = "swd"
decoder="swd"
version = 1
label = "SWD"   # its track's name

[decode.inputs]
SWCLK = "SWCLK"
SWDIO = "SWDIO"
"#;
const D2: &str = r#"
[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }
settings = { idr = [0x24770011], dp = 0x2BA01477 }
"#;

fn with_tables() -> String {
    [&head_1_1(), D1, A, D2, B, C, TAIL].concat()
}

/// A table whose fields a recipe keeps keeps its text, comments and all; one it changes keeps
/// how each field that doesn't change is written, its header line and the comments above it; a
/// table it adds goes after them, in its order, where the file's first table stood.
#[test]
fn decode_keeps_what_does_not_change_as_written() {
    let recipe = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\nlabel = \"SWD\"\n\
                  inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n\n[[decode]]\nid = \"adi\"\n\
                  decoder = \"adiv5\"\nversion = 1\ninputs = { transfers = { analysis = \"swd\" } }\n\
                  settings = { idr = [0x24770011], dp = 1 }\n\n[[decode]]\nid = \"clock\"\n\
                  decoder = \"clock\"\nversion = 1\ninputs = { clock = \"SWCLK\" }\n";
    let out = ok(&with_tables(), &decode_op(recipe));
    let adi = "\n[[decode]]\nid = \"adi\"\ndecoder = \"adiv5\"\nversion = 1\n\
               inputs = { transfers = { analysis = \"swd\" } }\n\
               settings = { idr = [0x24770011], dp = 1 }\n";
    let clock = "\n[[decode]]\nid = \"clock\"\ndecoder = \"clock\"\nversion = 1\n\
                 inputs = { clock = \"SWCLK\" }\n";
    assert_eq!(out, [&head_1_1(), D1, adi, clock, A, B, C, TAIL].concat());
    // A field of the first table changed: its comment, header and sub-table stay as written.
    let relabelled = recipe.replace("label = \"SWD\"\n", "");
    let out = ok(&with_tables(), &decode_op(&relabelled));
    let d1 = D1.replace("label = \"SWD\"   # its track's name\n", "");
    assert!(
        out.starts_with(&[head_1_1().as_str(), &d1].concat()),
        "{out}"
    );
}

/// A recipe with no tables takes the file's out, with the comments above them; the file keeps
/// format 1.1.
/// A number is the same however it is written: a float's zeros and its exponent stay, and so does
/// a whole number written as a float, which a table of the same settings gives as an integer.
#[test]
fn decode_keeps_a_number_that_does_not_change_as_written() {
    let settings = "settings = { share = 0.250, whole = 2.0, far = 1e3, many = [1, 2.50] }\n";
    let table =
        "[[decode]]\nid = \"a\"\ndecoder = \"later\"\nversion = 1\ninputs = { A = \"A\" }\n";
    let text = format!("format = \"tickwave-annotations/1.1\"\n\n{table}{settings}");
    let given = |settings: &str| ok(&text, &decode_op(&format!("{table}{settings}")));
    let same = "settings = { share = 0.25, whole = 2, far = 1000.0, many = [1, 2.5] }\n";
    assert_eq!(given(same), text);
    let other = same.replace("0.25", "0.5");
    assert_eq!(given(&other), text.replace("0.250", "0.5"));
}

#[test]
fn decode_with_no_tables_takes_them_out_and_keeps_the_format() {
    let out = ok(&with_tables(), &decode_op(""));
    assert_eq!(out, [&head_1_1(), A, B, C, TAIL].concat());
    // A 1.0 file with none stays 1.0.
    assert_eq!(ok(&fixture(), &decode_op("")), fixture());
}

const EYE: &str = r#"
# The eye.
[[persistence]]
id = "eye"
anchor = "SWCLK:rise"   # where the target samples
around = "-20ns..80ns"

[[persistence.traces]]
channel = "SWDIO"
"#;

/// The views listed are the file's, in that order: one given by its id alone keeps its text, one
/// given fields has those changed, and one not listed goes. A new one stands after the decoders,
/// and has the file name 1.3.
#[test]
fn persistence_sets_the_views_listed() {
    let op = |tables: serde_json::Value| {
        serde_json::json!({"op": "persistence", "tables": tables}).to_string()
    };
    let later = |minor: &str| HEAD.replace("annotations/1\"", &format!("annotations/1.{minor}\""));
    let new = serde_json::json!({
        "id": "bytes", "anchor": "tx/byte", "around": "-1 us..9 us", "label": null,
        "traces": [{"channel": "TX"}],
    });
    let written = "\n[[persistence]]\nid = \"bytes\"\nanchor = \"tx/byte\"\n\
                   around = \"-1 us..9 us\"\ntraces = [{ channel = \"TX\" }]\n";
    let first = ok(&with_tables(), &op(serde_json::json!([new])));
    let parts = [&later("3"), D1, written, A, D2, B, C, TAIL];
    assert_eq!(first, parts.concat());

    let with = |eye: &str| [&later("4"), D1, eye, A, B, C, TAIL].concat();
    let text = with(EYE);
    let eye = serde_json::json!({"id": "eye"});
    assert_eq!(ok(&text, &op(serde_json::json!([eye]))), text);
    let both = ok(&text, &op(serde_json::json!([new, eye])));
    assert_eq!(both, with(&[written, EYE].concat()));
    let same = serde_json::json!([{"id": "eye", "traces": [{"channel": "SWDIO"}]}]);
    assert_eq!(ok(&text, &op(same)), text);
    let part = serde_json::json!([{"id": "eye", "span": "0 s..1 ms", "around": "0 s..1 us"}]);
    let changed = EYE.replace("\"-20ns..80ns\"\n", "\"0 s..1 us\"\nspan = \"0 s..1 ms\"\n");
    assert_eq!(ok(&text, &op(part)), with(&changed));
    let whole = ok(
        &with(&changed),
        &op(serde_json::json!([{"id": "eye", "span": null}])),
    );
    assert_eq!(whole, with(&EYE.replace("-20ns..80ns", "0 s..1 us")));
    assert_eq!(ok(&text, &op(serde_json::json!([]))), with(""));
    refused(&text, &op(serde_json::json!([{"anchor": "SWCLK:rise"}])));
}

/// Tables go at the file's end where it has no annotation, before the comments that close it,
/// with its line ends.
#[test]
fn decode_in_a_file_without_annotations_writes_its_line_ends() {
    let text = format!("{HEAD}{TAIL}").replace('\n', "\r\n");
    let out = ok(&text, &decode_op(SWD_TABLE));
    let want = format!("{}\n{SWD_TABLE}{TAIL}", head_1_1()).replace('\n', "\r\n");
    assert_eq!(out, want);
}

/// Tables given as JSON, as a page holds them, go in as `recipe_text` writes them: the file the
/// same recipe gives, and a setting whose text needs escaping reads back equal.
#[test]
fn decode_takes_tables_as_json_and_a_setting_that_needs_escaping_reads_back_equal() {
    let tricky = "a \"quote\", a back\\slash and a\nnewline";
    let tables = serde_json::json!([
        {"id": "swd", "decoder": "swd", "version": 1, "label": null,
         "inputs": {"SWCLK": "SWCLK", "SWDIO": "SWDIO"}, "settings": {"note": tricky}},
        {"id": "adi", "decoder": "adiv5", "version": 1, "label": "ADIv5",
         "inputs": {"transfers": {"analysis": "swd"}}, "settings": {"pause": "20 ms", "on": true}},
    ]);
    let out = ok(
        &fixture(),
        &serde_json::json!({"op": "decode", "tables": tables}).to_string(),
    );
    let (read, problems) = analyses(&out, &[], &header());
    assert!(problems.is_empty(), "{problems:?}\n{out}");
    let given: Vec<Analysis> = serde_json::from_value(tables).unwrap();
    assert_eq!(read, given, "{out}");
    assert_eq!(read[0].settings["note"], tricky);
    assert_eq!(
        ok(&fixture(), &decode_op(&recipe_text(&given).unwrap())),
        out
    );
    // A recipe and tables both, or neither, is refused.
    for op in [
        serde_json::json!({"op": "decode", "recipe": "", "tables": []}),
        serde_json::json!({"op": "decode"}),
    ] {
        assert_eq!(
            refused(&fixture(), &op.to_string()),
            "decode takes a recipe or tables, one of them"
        );
    }
}

/// Tables given as JSON are held to the rules a recipe's are, and refused as a recipe is.
#[test]
fn decode_holds_tables_given_as_json_to_a_recipes_rules() {
    let swd = serde_json::json!({"id": "swd", "decoder": "swd", "version": 1, "label": null,
        "inputs": {"SWCLK": "SWCLK", "SWDIO": "SWDIO"}, "settings": {}});
    let twice = serde_json::json!({"op": "decode", "tables": [swd, swd]}).to_string();
    assert_eq!(
        refused(&fixture(), &twice),
        "decode \"swd\": id is used twice"
    );
    assert_eq!(
        refused(&fixture(), &decode_op(&format!("{SWD_TABLE}\n{SWD_TABLE}"))),
        "decode \"swd\": id is used twice"
    );
    let spaced = serde_json::json!({"op": "decode", "tables": [
        {"id": "a b", "decoder": "swd", "version": 1, "inputs": {}, "settings": {}}]});
    assert_eq!(
        refused(&fixture(), &spaced.to_string()),
        "decode 1: id \"a b\": an id holds no whitespace, '/' or '\\'"
    );
}

#[test]
fn decode_refuses_tables_that_break_the_rules_and_files_it_cannot_hold_them_in() {
    for (recipe, wanted) in [
        (
            "x = 1\n",
            "the recipe holds [[decode]] tables and nothing else, not x",
        ),
        (
            "[[decode]]\nid = \"a b\"\ndecoder = \"swd\"\nversion = 1\ninputs = {}\n",
            "decode 1: id \"a b\": an id holds no whitespace, '/' or '\\'",
        ),
        (
            &format!("{SWD_TABLE}\n{SWD_TABLE}"),
            "decode \"swd\": id is used twice",
        ),
    ] {
        assert_eq!(refused(&fixture(), &decode_op(recipe)), wanted, "{recipe}");
    }
    let inline = format!("{}decode = []\n", head_1_1());
    assert_eq!(
        refused(&inline, &decode_op(SWD_TABLE)),
        "`decode` is an inline array, `decode = [...]`; the editor edits `[[decode]]` tables only"
    );
    let unnamed = "recording_id = \"x\"\n";
    assert_eq!(
        refused(unnamed, &decode_op(SWD_TABLE)),
        "the file names no format, and [[decode]] tables need \"tickwave-annotations/1.1\""
    );
    let other = "format = \"tickwave-annotations/2\"\n";
    assert_eq!(
        refused(other, &decode_op(SWD_TABLE)),
        "the file's format is \"tickwave-annotations/2\", not tickwave-annotations/1"
    );
    assert!(
        refused(&fixture(), r#"{"op": "decode", "recipe": "", "x": 1}"#)
            .starts_with("the edit: unknown field `x`")
    );
}

/// The editor reads a recipe through `toml_edit` as a recipe file is read through the `toml`
/// crate: the same analyses, or the same problems, over recipes that hold every kind of value a
/// setting can be given, nested and dotted, and ones that break the rules or aren't TOML.
#[test]
fn the_editor_reads_a_recipe_as_a_recipe_file_is_read() {
    use escapement_tickwave_format::annotations::{recipe, recipe_edited};
    let fixtures = ["cjtag", "jtag-dap"].map(|f| {
        let path = format!(
            "{}/../../web/fixtures/{f}.recipe.toml",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(path).unwrap()
    });
    let settings = [
        "turnaround = 2",
        "x = -0.0\ny = 1.5e3\nz = inf\nw = nan",
        "list = [1, \"a\", [true, 2.5], { k = 1 }]",
        "at = 1979-05-27T07:32:00Z\nday = 1979-05-27\nlocal = 07:32:00.5\nnaive = 1979-05-27T00:32:00",
        "nested = { a = { b = [] } }",
        "big = 9223372036854775807\nhex = 0xff\nbin = 0b101\noct = 0o17",
        "s = 'lit'\nm = \"\"\"\nmulti\nline\"\"\"",
    ];
    let mut cases: Vec<String> = fixtures.to_vec();
    for s in settings {
        cases.push(format!("{SWD_TABLE}[decode.settings]\n{s}\n"));
        cases.push(format!(
            "{SWD_TABLE}settings = {{ {} }}\n",
            s.replace('\n', ", ")
        ));
    }
    cases.extend(
        [
            "",
            "# nothing\n",
            "x = 1\n",
            "decode = 1\n",
            "decode = [1, 2]\n",
            "decode = []\n",
            "[[decode]]\n",
            "[[decode]\nid = \"a\"\n",
            "a = \n",
            "id = 'unterminated\n",
            "[[decode]]\nid = \"a\"\nid = \"b\"\n",
            "[[decode]]\nid = \"a b\"\ndecoder = \"swd\"\nversion = 1\ninputs = {}\n",
            "[decode]\nid = \"swd\"\n",
            "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\ninputs.SWCLK = \"SWCLK\"\ninputs.SWDIO = \"SWDIO\"\n",
        ]
        .map(str::to_owned),
    );
    cases.push(format!("{SWD_TABLE}\n{SWD_TABLE}"));
    let mut refused = 0;
    for text in &cases {
        let (theirs, ours) = (recipe(text), recipe_edited(text));
        assert_eq!(ours, theirs, "{text}");
        refused += usize::from(ours.is_err());
    }
    assert!(
        refused > 5 && refused < cases.len() - 5,
        "{refused} of {}",
        cases.len()
    );
}

/// A `Decode` op, and each annotation edit, leaves the overlay tables byte for byte, comments and
/// inline traces included, and a 1.2 file stays 1.2.
#[test]
fn edits_leave_the_overlay_tables_alone() {
    const OVERLAY: &str = "\n# Both rails.\n[[overlay]]\nlabel = \"Rails\"   # the row's name\nscale = \"own\"\n\
                           traces = [ { channel = \"V\" }, { channel = \"I\", dash = [2, 1] } ]\n";
    const LATER: &str = "\n[[overlay]]\nscale = \"shared\"\n\n[[overlay.traces]]\nchannel = \"A\"\n\n\
                         [[overlay.traces]]\nchannel = \"B\"\n";
    let head = HEAD.replace("\"tickwave-annotations/1\"", "\"tickwave-annotations/1.2\"");
    let text = [head.as_str(), OVERLAY, A, B, LATER, C, TAIL].concat();
    let keeps = |op: &str, out: &str| {
        assert!(out.starts_with(&head), "{op}: the format changed:\n{out}");
        assert_eq!(out.matches(OVERLAY).count(), 1, "{op}:\n{out}");
        assert_eq!(out.matches(LATER).count(), 1, "{op}:\n{out}");
    };
    for op in [
        decode_op(SWD_TABLE),
        decode_op(""),
        r#"{"op": "insert", "index": 0, "fields": {"id": "new", "start": 1}}"#.to_owned(),
        r#"{"op": "remove", "index": 1}"#.to_owned(),
        r#"{"op": "move", "from": 2, "to": 0}"#.to_owned(),
    ] {
        let out = edit_json(&text, &op).unwrap_or_else(|e| panic!("{op}: {e}"));
        keeps(&op, &out);
    }
    // The recipe's tables go before the first annotation, after the overlay before it; taken out
    // again, the file is as it was.
    let with = ok(&text, &decode_op(SWD_TABLE));
    assert_eq!(
        with,
        [
            head.as_str(),
            OVERLAY,
            "\n",
            SWD_TABLE,
            A,
            B,
            LATER,
            C,
            TAIL
        ]
        .concat()
    );
    assert_eq!(ok(&with, &decode_op("")), text);
}

/// One table is set at a time: a new one after the file's last, or the one whose traces are on the
/// channels named. Every other byte stays, and a table left with one trace goes with its comment.
#[test]
fn overlay_sets_one_table() {
    let op = |of: &[&str], fields: serde_json::Value| {
        let of = (!of.is_empty()).then_some(of);
        serde_json::json!({"op": "overlay", "of": of, "fields": fields}).to_string()
    };
    let traces = |on: &[&str]| -> serde_json::Value {
        on.iter()
            .map(|c| serde_json::json!({"channel": c}))
            .collect()
    };
    const RAILS: &str = "\n# Both rails.\n[[overlay]]\nlabel = \"Rails\"   # the row's name\nscale = \"own\"\n\
                         traces = [ { channel = \"V\" }, { channel = \"I\", dash = [2, 1] } ]\n";
    const AB: &str =
        "\n[[overlay]]\nscale = \"shared\"\ntraces = [{ channel = \"A\" }, { channel = \"B\" }]\n";
    let later = HEAD.replace("annotations/1\"", "annotations/1.2\"");
    let new = op(
        &[],
        serde_json::json!({"scale": "shared", "traces": traces(&["A", "B"])}),
    );
    let first = ok(&fixture(), &new);
    assert_eq!(first, [&later, AB, A, B, C, TAIL].concat());

    let with = |rails: &str, ab: &str| [&later, rails, A, B, ab, C, TAIL].concat();
    let one = [&later, A, RAILS, B, C, TAIL].concat();
    assert_eq!(ok(&one, &new), [&later, A, RAILS, AB, B, C, TAIL].concat());

    // The table that names them in that order, and no other.
    let text = with(RAILS, AB);
    let of = ["V", "I"];
    let alone = op(&of, serde_json::json!({"label": null, "scale": "own"}));
    let unnamed = RAILS.replace("label = \"Rails\"   # the row's name\n", "");
    assert_eq!(ok(&text, &alone), with(&unnamed, AB));
    let third = op(
        &["A", "B"],
        serde_json::json!({"traces": traces(&["A", "B", "I"])}),
    );
    let more = AB.replace("\"B\" }", "\"B\" }, { channel = \"I\" }");
    assert_eq!(ok(&text, &third), with(RAILS, &more));
    assert_eq!(
        refused(&text, &op(&["I", "V"], serde_json::json!({"label": "x"}))),
        "no `[[overlay]]` table has traces on [\"I\", \"V\"]"
    );

    let split = op(&of, serde_json::json!({"traces": traces(&["V"])}));
    assert_eq!(ok(&text, &split), with("", AB));
    let bare = "\n[[overlay]]\nscale = \"shared\"\n\n[[overlay.traces]]\nchannel = \"A\"\n\n\
                [[overlay.traces]]\nchannel = \"B\"\n";
    let gone = op(&["A", "B"], serde_json::json!({"traces": null}));
    assert_eq!(ok(&with(RAILS, bare), &gone), with(RAILS, ""));
    let label = op(&["A", "B"], serde_json::json!({"label": "Both"}));
    let named = bare.replace("scale", "label = \"Both\"\nscale");
    assert_eq!(ok(&with(RAILS, bare), &label), with(RAILS, &named));
}

/// A trace that stays in an `[[overlay]]` or `[[persistence]]` table keeps its comment, its spacing
/// and a later version's keys as others come, change and go.
#[test]
fn a_trace_that_stays_keeps_what_is_written_of_it() {
    let overlay = |of: &[&str], traces: serde_json::Value| {
        serde_json::json!({"op": "overlay", "of": of, "fields": {"traces": traces}}).to_string()
    };
    const RAILS: &str = "\n[[overlay]]\nscale = \"own\"\ntraces = [\n  # The supply.\n  \
                         { channel = \"V\", smooth = 2 },\n  # Its sensor's.\n  \
                         { channel = \"I\", dash = [2, 1] },\n]\n";
    let head = HEAD.replace("annotations/1\"", "annotations/1.9\"");
    let with = |tables: &str| [&head, tables, A, B, C, TAIL].concat();
    let text = with(RAILS);

    let (v, i) = (
        serde_json::json!({"channel": "V"}),
        serde_json::json!({"channel": "I", "dash": [2, 1]}),
    );
    let third = overlay(&["V", "I"], serde_json::json!([v, i, {"channel": "P"}]));
    let more = RAILS.replace("[2, 1] },\n", "[2, 1] },\n  { channel = \"P\" },\n");
    assert_eq!(ok(&text, &third), with(&more));
    let last = overlay(&["V", "I", "P"], serde_json::json!([i, {"channel": "P"}]));
    let less = more.replace("  # The supply.\n  { channel = \"V\", smooth = 2 },\n", "");
    assert_eq!(ok(&with(&more), &last), with(&less));
    let plain = overlay(&["V", "I"], serde_json::json!([v, {"channel": "I"}]));
    assert_eq!(
        ok(&text, &plain),
        with(&RAILS.replace(", dash = [2, 1]", ""))
    );

    const LAID: &str = "\n[[persistence]]\nid = \"eye\"\n\
                        anchor = { channel = \"SCL\", edge = \"rise\" }\naround = \"-1 us..9 us\"\n";
    let laid = |traces: serde_json::Value| {
        let eye = serde_json::json!({"id": "eye", "traces": traces});
        serde_json::json!({"op": "persistence", "tables": [eye]}).to_string()
    };
    let one = [
        LAID,
        "traces = [ { channel = \"SCL\", smooth = 2 }, { channel = \"SDA\" } ]\n",
    ]
    .concat();
    let (scl, sda) = (
        serde_json::json!({"channel": "SCL"}),
        serde_json::json!({"channel": "SDA"}),
    );
    let as_it_is = laid(serde_json::json!([scl, sda]));
    assert_eq!(ok(&with(&one), &as_it_is), with(&one));
    let gone = one.replace(", { channel = \"SDA\" }", "");
    assert_eq!(
        ok(&with(&one), &laid(serde_json::json!([scl]))),
        with(&gone)
    );
    let own = [
        LAID,
        "\n[[persistence.traces]]\nchannel = \"SCL\"\nsmooth = 2\n",
    ]
    .concat();
    assert_eq!(ok(&with(&own), &laid(serde_json::json!([scl]))), with(&own));
    let both = [
        LAID,
        "traces = [{ channel = \"SCL\", smooth = 2 }, { channel = \"SDA\" }]\n",
    ]
    .concat();
    assert_eq!(ok(&with(&own), &as_it_is), with(&both));
}

/// The role of the name given has its fields set, and one that no table has goes after the last. The
/// file's format stays, as every version has roles.
#[test]
fn role_sets_the_table_of_its_name() {
    let op =
        |fields: serde_json::Value| serde_json::json!({"op": "role", "fields": fields}).to_string();
    let new = serde_json::json!({"name": "charger", "label": "charger drives", "dash": [2, 1], "colour": null});
    const CHARGER: &str =
        "\n[[role]]\nname = \"charger\"\nlabel = \"charger drives\"\ndash = [2, 1]\n";
    const PROBE: &str = "\n# The probe's own.\n[[role]]\nname = 'probe'   # as the decoder has it\ncolour = \"#2060c0\"\n";
    let first = ok(&fixture(), &op(new.clone()));
    assert_eq!(first, [HEAD, CHARGER, A, B, C, TAIL].concat());
    let text = [HEAD, PROBE, A, B, C, TAIL].concat();
    let both = ok(&text, &op(new));
    assert_eq!(both, [HEAD, PROBE, CHARGER, A, B, C, TAIL].concat());
    let night = op(serde_json::json!({"name": "probe", "colour": ["#2060c0", "#70a0ff"]}));
    let night = ok(&both, &night);
    let pair = PROBE.replace("\"#2060c0\"", "[\"#2060c0\", \"#70a0ff\"]");
    assert_eq!(night, [HEAD, &pair, CHARGER, A, B, C, TAIL].concat());
    resolved(&night);
    assert_eq!(
        refused(&text, &op(serde_json::json!({"label": "x"}))),
        "a role has a name"
    );
}

/// `op` on `text`, and `op` again on what it gave, which changes nothing.
fn viewed(text: &str, op: &str) -> String {
    let out = ok(text, op);
    assert_eq!(ok(&out, op), out, "again");
    out
}

/// A `[view]` table goes before the file's first table, and holds what is given; the rest of the
/// file stays as it was.
#[test]
fn view_puts_a_table_before_the_others() {
    let op =
        r#"{"op": "view", "channels": ["SWDIO", "SWCLK"], "start": "317.8 us", "end": 400000}"#;
    let new = "\n[view]\nchannels = [\"SWDIO\", \"SWCLK\"]\nstart = \"317.8 us\"\nend = 400000\n";
    assert_eq!(viewed(&fixture(), op), [HEAD, new, A, B, C, TAIL].concat());
    let crlf = |s: &str| s.replace('\n', "\r\n");
    assert_eq!(
        viewed(&crlf(&fixture()), op),
        crlf(&[HEAD, new, A, B, C, TAIL].concat())
    );
    // A file of no tables, without a last line end; and one of nothing at all.
    assert_eq!(viewed(HEAD.trim_end(), op), format!("{HEAD}{new}"));
    assert_eq!(viewed("", op), new.trim_start());
    for nothing in [r#"{"op": "view"}"#, r#"{"op": "view", "channels": []}"#] {
        assert_eq!(viewed(&fixture(), nothing), fixture());
    }
}

/// A `[view]` table the file has takes what is given and loses the rest, but for its colour, and
/// its channels where the edit doesn't say; what stays keeps how it is written.
#[test]
fn view_changes_the_table_the_file_has() {
    const VIEW: &str = "\n# How it opens.\n[ view ]  # by hand\nchannels = [ 'SWDIO' ]   # the one that matters\nend  =  '1 ms'\ncolour = [\"#d9480f\", \"#ff8a50\"]\n";
    let with = |view: &str| [HEAD, A, view, B, C, TAIL].concat();
    let text = with(VIEW);
    let to = |op: &str, view: &str| assert_eq!(viewed(&text, op), with(view), "{op}");
    to(
        r#"{"op": "view", "start": 5, "end": "1 ms"}"#,
        &VIEW.replace("end  =", "start = 5\nend  ="),
    );
    to(
        r#"{"op": "view", "channels": ["SWCLK"], "end": "2 ms"}"#,
        &VIEW
            .replace("[ 'SWDIO' ]", "[\"SWCLK\"]")
            .replace("'1 ms'", "\"2 ms\""),
    );
    let colour = "\n# How it opens.\n[ view ]  # by hand\ncolour = [\"#d9480f\", \"#ff8a50\"]\n";
    to(r#"{"op": "view", "channels": []}"#, colour);
    // With no colour, nothing of it is left, its comments with it.
    let plain = with("\n# How it opens.\n[view]\nstart = 3\n");
    assert_eq!(viewed(&plain, r#"{"op": "view"}"#), with(""));
}

/// The errors that are expected are set where the edit gives them, and stay where it doesn't. A file
/// given some names 1.4, and keeps that once it has none.
#[test]
fn view_lists_the_errors_that_are_expected() {
    let with = |head: &str, view: &str| [head, view, A, B, C, TAIL].concat();
    let later = HEAD.replace("annotations/1\"", "annotations/1.4\"");
    assert_ne!(later, HEAD);
    let op = r#"{"op": "view", "start": 3, "expected": ["No \"answer\""], "expected_kinds": ["i2c/no-answer"]}"#;
    let view =
        "\n[view]\nstart = 3\nexpected = ['No \"answer\"']\nexpected_kinds = [\"i2c/no-answer\"]\n";
    let out = viewed(&fixture(), op);
    assert_eq!(out, with(&later, view));
    let moved = viewed(&out, r#"{"op": "view", "start": 5}"#);
    assert_eq!(moved, with(&later, &view.replace('3', "5")));
    let none = r#"{"op": "view", "expected": [], "expected_kinds": []}"#;
    assert_eq!(viewed(&moved, none), with(&later, ""));
    assert_eq!(viewed(&fixture(), none), fixture());
    let newer = with(&HEAD.replace("annotations/1\"", "annotations/1.7\""), "");
    assert!(viewed(&newer, op).contains("annotations/1.7\""));
    refused(&fixture().replace("annotations/1\"", "notes/1\""), op);
}

/// So are the decoders that are hidden, and what is expected stays as it is.
#[test]
fn view_lists_the_decoders_that_are_hidden() {
    let with = |head: &str, view: &str| [head, view, A, B, C, TAIL].concat();
    let later = HEAD.replace("annotations/1\"", "annotations/1.4\"");
    let hide = r#"{"op": "view", "hidden_decoders": ["i2c", "spi"]}"#;
    let hidden = "hidden_decoders = [\"i2c\", \"spi\"]\n";
    let out = viewed(&fixture(), hide);
    assert_eq!(out, with(&later, &format!("\n[view]\n{hidden}")));
    let expected = "expected = [\"NAK\"]\n";
    let out = viewed(&out, r#"{"op": "view", "expected": ["NAK"]}"#);
    assert_eq!(out, with(&later, &format!("\n[view]\n{expected}{hidden}")));
    let none = r#"{"op": "view", "hidden_decoders": []}"#;
    let left = with(&later, &format!("\n[view]\n{expected}"));
    assert_eq!(viewed(&out, none), left);
    refused(&fixture().replace("annotations/1\"", "notes/1\""), hide);
}

/// A table under `[view]`, as a later version may write, stays where it stands, and stays the only
/// one of its name.
#[test]
fn view_leaves_the_tables_under_it_alone() {
    const MORE: &str = "\n[view.more]  # by a later version\nrows = 3\n\n[[view.marks]]\nat = 1\n";
    let with = |view: &str| [HEAD, view, MORE, A, B, C, TAIL].concat();
    let five = r#"{"op": "view", "start": 5}"#;
    let view = "\n[view]\nstart = 3\nmore_of.this = 1\n";
    let text = with(view);
    assert_eq!(viewed(&text, five), with(&view.replace('3', "5")));
    let nothing = with("\n[view]\nstart = 3\n");
    assert_eq!(viewed(&nothing, r#"{"op": "view"}"#), with(""));
    assert_eq!(viewed(&with(""), five), with("\n[view]\nstart = 5\n"));
}

/// A view written inline stays so, every other byte as it was; one of dotted keys becomes a table
/// where the edit changes it, and what isn't a table is refused.
#[test]
fn view_takes_one_written_otherwise() {
    let header = header();
    let with = |view: &str| {
        format!("\u{feff}{HEAD}# How it opens.\nview = {view}   # as I left it\n{A}{B}{C}{TAIL}")
    };
    assert_eq!(
        viewed(
            &with("{ channels = ['SWDIO'], start = 5 }"),
            r#"{"op": "view", "end": 9000}"#
        ),
        with("{ channels = ['SWDIO'], end = 9000 }")
    );
    for written in [
        "view = { channels = [\"SWDIO\"], start = 5, colour = \"#d9480f\" }\n",
        "view.channels = [\"SWDIO\"]\nview.start = 5\nview.colour = \"#d9480f\"\n",
    ] {
        let text = format!("{HEAD}{written}{A}{B}{C}{TAIL}");
        let out = viewed(&text, r#"{"op": "view", "end": 9000}"#);
        let view = annotations::view(&out, &header).unwrap().unwrap();
        assert_eq!(view.channels.as_deref(), Some(&["SWDIO".to_owned()][..]));
        assert_eq!((view.start, view.end), (None, Some(9000)));
        assert!(view.colour.is_some());
        assert_eq!(resolved(&out), resolved(&text));
    }
    let why = refused(&format!("{HEAD}view = 3\n"), r#"{"op": "view", "end": 9}"#);
    assert_eq!(why, "`view` is not a table");
}

/// `rec.agent.jsonl` added to `text`'s includes, and added again, which changes nothing.
fn with_include(text: &str) -> String {
    let op = r#"{"op": "include", "file": "rec.agent.jsonl"}"#;
    let out = ok(text, op);
    assert_eq!(ok(&out, op), out, "again");
    out
}

/// The included file goes last, so the view still opens at the annotation it did, and the sidecar
/// checks with both files.
#[test]
fn include_adds_a_file_after_those_the_file_has() {
    const AGENT: &str = r#"{"format": "tickwave-annotations/1", "source": "agent", "recording_id": "blake3:00ff000000000000000000000000000000000000000000000000000000000000"}
{"id": "runt/7", "start": 7}
"#;
    let text = fixture();
    let out = with_include(&text);
    assert_eq!(
        out,
        text.replace(
            "[ \"rec.wire_swd.jsonl\" ]",
            "[ \"rec.wire_swd.jsonl\", \"rec.agent.jsonl\" ]"
        )
    );
    let included = [
        ("rec.wire_swd.jsonl", GENERATED),
        ("rec.agent.jsonl", AGENT),
    ]
    .map(|(name, text)| Included { name, text });
    let all = resolve(&out, &included, &header(), Some("rec.tickwave")).unwrap();
    let ids: Vec<_> = all.annotations.iter().map(|a| &*a.id).collect();
    assert_eq!(
        ids[3..],
        ["wire_swd/misread/412000", "agent/runt/7"],
        "{ids:?}"
    );
}

/// One line changes or one is added, whatever the list's layout, the line ends and the last line's
/// end. Every other byte stays.
#[test]
fn include_changes_one_line_of_the_file() {
    let head = HEAD.replace("include = [ \"rec.wire_swd.jsonl\" ]\n", "");
    let crlf = |s: &str| s.replace('\n', "\r\n");
    let new = "include = [\"rec.agent.jsonl\"]\n";
    let rest = [A, B, C, TAIL].concat();
    // Without a list, on a line of its own below the recording's id.
    assert_eq!(
        with_include(&(head.clone() + &rest)),
        head.clone() + new + &rest
    );
    assert_eq!(
        with_include(&crlf(&(head.clone() + &rest))),
        crlf(&(head.clone() + new + &rest))
    );
    let commented = format!("{}  # its id\nlater = 1", head.trim_end());
    assert_eq!(
        with_include(&commented),
        commented.replace("later", &format!("{new}later"))
    );
    let unended = head.trim_end();
    assert_eq!(
        with_include(unended),
        format!("{unended}\n{}", new.trim_end())
    );
    // With one, after its last name.
    for (list, with) in [
        ("[]", "[\"rec.agent.jsonl\"]"),
        (
            "[\n  # none yet\n]",
            "[\"rec.agent.jsonl\"\n  # none yet\n]",
        ),
        (
            "['a.jsonl',]  # c",
            "['a.jsonl', \"rec.agent.jsonl\",]  # c",
        ),
        (
            "[\n  'a.jsonl',  # a\n  'b.jsonl'   # b\n]",
            "[\n  'a.jsonl',  # a\n  'b.jsonl', \"rec.agent.jsonl\"   # b\n]",
        ),
    ] {
        let file = |list: &str| format!("{head}include={list}\n{rest}");
        assert_eq!(with_include(&file(list)), file(with));
        assert_eq!(with_include(&crlf(&file(list))), crlf(&file(with)));
    }
    // A file whose annotations the editor can't edit takes one too.
    let inline = format!("{head}annotation = [{{ id = \"a\", start = 1 }}]\n");
    assert_eq!(
        with_include(&inline),
        inline.replace("annotation =", &format!("{new}annotation ="))
    );
}

#[test]
fn include_leaves_a_file_listed_already_and_refuses_what_it_cannot_add_to() {
    let op = r#"{"op": "include", "file": "rec.agent.jsonl"}"#;
    for list in [
        "['rec.agent.jsonl', 'a.jsonl']",
        "[\"rec\\u002eagent.jsonl\"]",
    ] {
        let text = format!("include = {list}\n");
        assert_eq!(ok(&text, op), text);
    }
    for text in ["include = 'rec.agent.jsonl'\n", "[[include]]\n"] {
        assert_eq!(refused(text, op), "`include` is not a list");
    }
    // A line below the header of a `[recording_id]` table would be that table's.
    for text in ["", "format = 'x'\n", "format = 'x'\n[recording_id]\n"] {
        assert_eq!(
            refused(text, op),
            "the file has no `recording_id` for `include` to follow"
        );
    }
}
