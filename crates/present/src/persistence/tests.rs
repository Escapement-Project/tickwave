use super::*;
use escapement_tickwave_format::annotations;
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::edit::{Op, edit};

const CLOCK: u64 = 1_000_000_000;

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().into()
}

fn list<T>(v: &Value, of: impl Fn(&Value) -> T) -> Vec<T> {
    v.as_array()
        .map_or_else(Vec::new, |l| l.iter().map(of).collect())
}

fn holds(v: &Value) -> Holds {
    serde_json::from_value(v.clone()).unwrap()
}

fn table(v: &Value) -> Persistence {
    serde_json::from_value(v.clone()).unwrap()
}

fn usual(v: &Value) -> Usual {
    serde_json::from_value(v.clone()).unwrap()
}

/// What the row's function gives.
fn given(row: &Value, all: &Value) -> Value {
    let args = &row["args"];
    let by = match args["whole"].as_bool() {
        Some(true) => By::Whole,
        _ => By::Shown,
    };
    let holds = holds(&all["holds"][args["holds"].as_str().unwrap_or("wires")]);
    let at = || Anchor::parse(args["at"].as_str().unwrap()).unwrap();
    let was = || table(&args["table"]);
    let anchors = |l: Vec<Anchor>| json!(l.iter().map(Anchor::to_string).collect::<Vec<_>>());
    match row["fn"].as_str().unwrap() {
        "usual" => {
            let spans = list(&args["spans"], |s| {
                (s[0].as_i64().unwrap(), s[1].as_i64().unwrap())
            });
            let usual = Usual::of(&spans, args["length"].as_i64().unwrap());
            let around = usual.around();
            let mut got = json!(usual);
            got["around"] = json!(around);
            got["reach"] = json!(usual.reach(around));
            got
        }
        "first" => json!(holds.first().map(|a| a.to_string())),
        "wires" => json!(holds.wires().map(|w| &w.name).collect::<Vec<_>>()),
        "kinds" => anchors(holds.kinds()),
        "rows" => json!(holds.rows(&at())),
        "every" => json!(holds.every(&at(), by)),
        "many" => json!(holds.many(&at(), args["n"].as_u64().unwrap(), by)),
        "named" => json!(holds.named(&was(), by)),
        "besides" => json!(holds.besides(&was(), by)),
        "made" => {
            let views = list(&args["views"], text);
            let views: Vec<&str> = views.iter().map(String::as_str).collect();
            json!(holds.made(&at(), usual(&args["usual"]), &views))
        }
        "taken_at" => json!(holds.taken_at(&was(), &at(), usual(&args["usual"]))),
        "with_row" => json!(holds.with_row(&was(), args["channel"].as_str().unwrap())),
        "without_row" => {
            let gone = list(&args["gone"], |k| k.as_u64().unwrap() as usize);
            json!(holds.without_row(&was(), &gone))
        }
        "written" => {
            let filed = Filed {
                ids: list(&args["ids"], |id| id.as_str().map(str::to_owned)),
                kept: list(&args["kept"], table),
            };
            let clock = Ratio::integer(CLOCK).unwrap();
            written(&list(&args["views"], table), &filed, clock)
                .map_or_else(|why| json!({ "refused": why }), |t| json!(t))
        }
        "renamed" => {
            let decoders = list(&args["decoders"], text);
            let channel = |c: &str| Some(args["channels"].get(c)?.as_str()?.to_owned());
            json!(renamed(&was(), channel, |id| decoders
                .iter()
                .any(|d| d == id)))
        }
        name => panic!("no function {name}"),
    }
}

/// `got` held to `expect`: an object expected of an object names only the keys checked.
fn matches(expect: &Value, got: &Value) -> bool {
    match (expect, got) {
        (Value::Object(e), Value::Object(g)) => (e.iter()).all(|(k, v)| {
            let none = v.is_null() && g.get(k).is_none();
            none || g.get(k).is_some_and(|w| matches(v, w))
        }),
        (Value::Array(e), Value::Array(g)) => {
            e.len() == g.len() && e.iter().zip(g).all(|(e, g)| matches(e, g))
        }
        _ => expect == got,
    }
}

#[test]
fn a_view_is_set_up_as_the_shared_table_says() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testdata/view/persistence-setup.json"
    );
    let all: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut wrong = Vec::new();
    for row in all["tests"].as_array().unwrap() {
        for row in row["rows"].as_array().unwrap() {
            let got = given(row, &all);
            // What a file is left with is checked whole: a field too many is a change too many.
            let right = match row["fn"] == "written" {
                true => got == row["expect"],
                false => matches(&row["expect"], &got),
            };
            if !right {
                wrong.push(format!("{} {}:\n  {got}", row["fn"], row["args"]));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A picture says what the line over the rows shows the reader, in one sentence.
#[test]
fn a_picture_says_what_a_view_is_taken_at() {
    let holds = holds(&json!({
        "channels": [{ "name": "D0", "shown": "SCL", "digital": true, "edges": 2 }],
        "decoders": [],
        "noted": [],
    }));
    let of = |more: Value| {
        let mut table = json!({
            "id": "a",
            "anchor": { "by": "edge", "channel": "D0", "edge": "rise" },
            "around": [0, 1],
            "traces": [{ "channel": "D0" }],
        });
        table
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        holds.said(&self::table(&table), By::Shown)
    };
    assert_eq!(of(json!({})), "At every rise of SCL");
    assert_eq!(
        of(json!({ "label": "The eye" })),
        "The eye, at every rise of SCL"
    );
    let within = json!({ "span": { "by": "annotation", "id": "nak-1" } });
    assert_eq!(
        of(within),
        "At every rise of SCL, within \u{201c}nak-1\u{201d}"
    );
}

/// The tables that `written` leaves in a file read back as the views they were written from, with the
/// file's own words round them kept.
#[test]
fn a_file_reads_back_as_the_views_it_was_left_with() {
    let header = Footer::parse_file(&crate::decoding::a_wire())
        .unwrap()
        .header;
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{}\"\n\n\
         [[persistence]]\nid = \"odd\"\nanchor = \"nothing\"\n\n\
         # why it is here\n[[persistence]]\nid = \"eye\"\nanchor = \"SWCLK:rise\"\n\
         around = \"-20ns .. 80ns\" # one bit\npaint = {{ channel = \"SWDIO\", role = \"r\" }}\n\
         traces = [{{ channel = \"SWDIO\", colour = [\"#112233\", \"#ddeeff\"] }}]\n\n[[role]]\nname = \"r\"\n",
        header.content_id
    );
    let read = |hand: &str| annotations::persistences(hand, &[], &header).0;
    let filed = Filed::of(&annotations::hand_keys(&hand).unwrap(), read(&hand));
    assert_eq!(filed.kept.len(), 1, "{hand}");
    let wire = |name: &str| Channel {
        name: name.into(),
        shown: name.into(),
        digital: true,
        ..Channel::default()
    };
    let holds = Holds {
        channels: vec![wire("SWCLK"), wire("SWDIO")],
        ..Holds::default()
    };
    let more = holds.with_row(&filed.kept[0], "SWCLK").unwrap();
    let mut new = (holds.made(&rise("SWDIO"), Usual::Between(7), &["eye"])).unwrap();
    new.span =
        Some(serde_json::from_value(json!({ "by": "ticks", "start": 1, "end": 3 })).unwrap());
    let views = [more, new];
    let tables = written(&views, &filed, header.timebase).unwrap().unwrap();
    let hand = edit(&hand, &Op::Persistence { tables }).unwrap();
    assert_eq!(read(&hand), views, "{hand}");
    for kept in [
        "# why it is here",
        "\"-20ns .. 80ns\" # one bit",
        "\"nothing\"",
    ] {
        assert!(hand.contains(kept), "{kept} in {hand}");
    }
}

/// Whatever a tick lasts, a time that is written reads back as it.
#[test]
fn a_time_reads_back_to_the_tick() {
    for (num, den) in [
        (1_000_000_000, 1),
        (187_500_000, 1),
        (48_000_000, 7),
        (3, 1),
        (1, 3),
    ] {
        let clock = Ratio::new(num, den).unwrap();
        for ticks in [-1_234_567, -1, 0, 1, 2, 3, 999, 1_000_001, 1 << 52] {
            let text = time(ticks, clock);
            let read = annotations::exact_ticks(&text, clock).unwrap().rounded();
            assert_eq!(read, Some(ticks), "{text} at {num}/{den}");
        }
    }
}
