use std::ops::Range;

use escapement_tickwave_egui::Clock;
use escapement_tickwave_egui::view::format::model::Ratio;
use serde::Deserialize;

use super::*;
use crate::setup_stand::{HeadStand, Rest};

/// In the table's order.
const WORDS: [What; 37] = [
    NOTE_ADDED,
    NOTE_TAKEN_OUT,
    NOTE_CHANGED,
    NOTE_MOVED,
    DECODER_ADDED,
    DECODER_TAKEN_OFF,
    DECODER_CHANGED,
    EXPECTED_CHANGED,
    ROWS_JOINED,
    ROWS_TAKEN_APART,
    VIEW_TAKEN_AWAY,
    VIEW_CHANGED,
    CHANGES_DISCARDED,
    ROW_HIDDEN,
    ROW_BROUGHT_BACK,
    ROW_KEPT,
    ROW_LET_SCROLL,
    ROW_MOVED,
    ROWS_CHANGED,
    SETUP_TAKEN,
    CHANNEL_RENAMED,
    UNIT_CHANGED,
    CHANNEL_TRIMMED,
    CHANNELS_TRIMMED,
    CHANNEL_MOVED,
    CHANNEL_TAKEN,
    CHANNEL_LEFT_OUT,
    CHANNEL_REMOVED,
    RECORDING_MOVED,
    RECORDING_HELD,
    RECORDING_LET_GO,
    RECORDING_STRETCHED,
    RECORDING_RENAMED,
    TITLE_CHANGED,
    METADATA_CHANGED,
    STORED_OTHERWISE,
    FILE_CHANGED,
];

#[derive(Debug, Deserialize, PartialEq)]
struct Word {
    what: String,
    away: Option<String>,
}

#[test]
fn the_words_are_the_tables() {
    #[derive(Deserialize)]
    struct Table {
        words: Vec<Word>,
    }
    let table: Table = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testdata/view/undo.json"
    )))
    .unwrap();
    let words = WORDS.map(|what| Word {
        what: what.says.english().to_owned(),
        away: what.to(&["{}", "{}"]).away,
    });
    assert_eq!(words[..], table.words[..]);
}

fn note(id: &str, label: &str) -> Fields {
    Fields {
        id: Some(id.to_owned()),
        label: (!label.is_empty()).then(|| label.to_owned()),
        ..Fields::default()
    }
}

fn table(id: &str, label: Option<&str>) -> Analysis {
    Analysis {
        id: id.to_owned(),
        decoder: id.to_owned(),
        version: 1,
        label: label.map(str::to_owned),
        inputs: Default::default(),
        settings: Default::default(),
    }
}

/// The words, those beside Undo, and what each way brings into sight.
type Parts<'a> = (&'a str, Option<&'a str>, Option<Sight>, Option<Sight>);

fn parts(said: Option<&Said>) -> Option<Parts<'_>> {
    said.map(|s| {
        (
            s.says.english(),
            s.away.as_deref(),
            s.back.clone(),
            s.forth.clone(),
        )
    })
}

fn noted(id: &str) -> Option<Sight> {
    Some(Sight::Note(id.to_owned()))
}

#[test]
fn a_change_of_the_notes_is_said_by_what_went_came_or_is_another() {
    let was = [note("a", "First"), note("b", "")];
    let said = |is: &[Fields]| notes_said(&was, is);
    let all = |is: &[Fields], want: Parts| assert_eq!(parts(said(is).as_ref()), Some(want));
    assert_eq!(said(&was), None);
    let out = "note taken out";
    all(&was[1..], (out, Some("Taken out: First"), noted("a"), None));
    all(&was[..1], (out, Some("Taken out: b"), noted("b"), None));
    all(&[], (out, Some("Taken out: First, b"), noted("a"), None));
    let more = [&was[..], &[note("c", "")]].concat();
    all(&more, ("note added", None, noted("c"), noted("c")));
    let renamed = [note("a", "Second"), note("b", "")];
    all(&renamed, ("note changed", None, noted("a"), noted("a")));
    let under_another = [note("z", "First"), note("b", "")];
    all(
        &under_another,
        ("note changed", None, noted("a"), noted("z")),
    );
    let turned = [note("b", ""), note("a", "First")];
    all(&turned, ("note moved", None, noted("a"), noted("a")));
}

#[test]
fn a_change_of_the_decoders_is_said_by_what_went_came_or_is_another() {
    let was = [table("swd", None), table("tx", Some("Console"))];
    let called = |t: &Analysis| t.label.clone().unwrap_or_else(|| t.id.to_uppercase());
    let all = |is: &[Analysis], want: Parts| {
        assert_eq!(parts(decoders_said(&was, is, called).as_ref()), Some(want));
    };
    let at = |id: &str| Some(Sight::Decoder(id.to_owned()));
    assert_eq!(decoders_said(&was, &was, called), None);
    let off = "decoder taken off";
    all(&was[..1], (off, Some("Taken off: Console"), at("tx"), None));
    all(&[], (off, Some("Taken off: SWD, Console"), at("swd"), None));
    let more = [&was[..], &[table("i2c", None)]].concat();
    all(&more, ("decoder added", None, at("i2c"), at("i2c")));
    let mut other = was.clone();
    other[0].version = 2;
    all(&other, ("decoder changed", None, at("swd"), at("swd")));
}

#[test]
fn the_rows_are_said_by_what_is_hidden_kept_or_moved() {
    let was = RowsStand {
        order: vec![0, 1, 2],
        ..RowsStand::default()
    };
    let names = (
        |c: usize| ["A", "B", "C"][c].to_owned(),
        |id: &str| id.to_uppercase(),
    );
    let all = |is: &RowsStand, want: Parts| {
        assert_eq!(parts(rows_said(&was, is, names).as_ref()), Some(want));
    };
    let at = |c: usize| Some(Sight::Channel(c));
    assert_eq!(rows_said(&was, &was, names), None);
    let hidden = RowsStand {
        hidden: vec![1],
        ..was.clone()
    };
    all(&hidden, ("row hidden", Some("Hidden: B"), at(1), None));
    let back = rows_said(&hidden, &was, names);
    let back = parts(back.as_ref());
    assert_eq!(back, Some(("row brought back", None, at(1), at(1))));
    let decoder = RowsStand {
        decoders: vec!["swd".to_owned()],
        ..was.clone()
    };
    let swd = Some(Sight::Decoder("swd".to_owned()));
    all(&decoder, ("row hidden", Some("Hidden: SWD"), swd, None));
    let kept = RowsStand {
        kept: vec![2],
        ..was.clone()
    };
    all(&kept, ("row kept at the top", None, at(2), at(2)));
    // The one that alone moved, whichever way.
    for (order, moved) in [(vec![2, 0, 1], 2), (vec![1, 2, 0], 0)] {
        let is = RowsStand {
            order,
            ..was.clone()
        };
        all(&is, ("row moved", None, at(moved), at(moved)));
    }
    let both = RowsStand {
        kept: vec![2],
        ..hidden
    };
    all(&both, ("rows changed", None, None, None));
}

#[test]
fn rows_joined_say_with_which() {
    let joined = shared((0, "I"), Some("V1"));
    assert_eq!(joined.away.as_deref(), Some("I is in one row with V1"));
    let apart = shared((0, "I"), None);
    assert_eq!(apart.away.as_deref(), Some("I has a row of its own"));
}

fn setup() -> SetupStand {
    let row = |channel: usize| RowStand {
        channel,
        take: true,
        name: String::new(),
        unit: String::new(),
        offset: 0,
        keep: None,
    };
    let head = || HeadStand {
        align: 0,
        clock: None,
        met: None,
    };
    SetupStand {
        rows: vec![row(0), row(1)],
        heads: vec![head(), head()],
        save_as: "x".to_owned(),
        rest: Rest::default(),
        rate: String::new(),
        taken: String::new(),
    }
}

/// What is said where `change` was done to `was`, the first channel lying 100 on.
fn setup_became(was: &SetupStand, change: impl FnOnce(&mut SetupStand)) -> Option<Said> {
    let mut is = was.clone();
    change(&mut is);
    let called = |c: usize| ["D0", "SDA"][c].to_owned();
    let on_axis = |c: usize, own: i64| own + if c == 0 { 100 } else { 0 };
    setup_said(was, &is, (called, on_axis))
}

#[test]
fn a_captures_setup_is_said_by_what_was_done_to_it() {
    let was = setup();
    let says = |change: fn(&mut SetupStand)| setup_became(&was, change).unwrap().says.english();
    assert_eq!(setup_became(&was, |_| {}), None);
    let renamed = setup_became(&was, |s| s.rows[1].name = "SCL".to_owned()).unwrap();
    assert_eq!(renamed.says.english(), "channel renamed");
    assert_eq!(renamed.back, Some(Sight::Channel(1)));
    assert_eq!(says(|s| s.rows[0].unit = "V".to_owned()), "unit changed");
    assert_eq!(says(|s| s.rows[0].offset = 5), "channel moved");
    assert_eq!(says(|s| s.rows[0].take = false), "channel left out");
    assert_eq!(says(|s| s.rows.swap(0, 1)), "row moved");
    assert_eq!(says(|s| s.heads[1].align = 5), "recording moved");
    assert_eq!(says(|s| s.save_as = "y".to_owned()), "recording renamed");
    assert_eq!(says(|s| s.rest.title = "T".to_owned()), "title changed");
    assert_eq!(
        says(|s| s.rest.meta = "a = b".to_owned()),
        "metadata changed"
    );
    assert_eq!(says(|s| s.rate = "1".to_owned()), "way it's stored changed");
}

#[test]
fn a_channel_removed_is_said_by_the_name_it_went_by() {
    let removed = |name: &str| {
        let mut was = setup();
        was.rows[0].name = name.to_owned();
        // More than one change: what else there was goes unsaid.
        let said = setup_became(&was, |s| {
            s.rows.remove(0);
            s.rows[0].take = false;
        });
        parts(said.as_ref()).map(|(says, away, back, forth)| {
            assert_eq!(
                (says, back, forth),
                ("channel removed", Some(Sight::Channel(0)), None)
            );
            away.unwrap().to_owned()
        })
    };
    assert_eq!(removed("").as_deref(), Some("Removed: D0"));
    assert_eq!(removed(" RX ").as_deref(), Some("Removed: RX"));
}

#[test]
fn a_recordings_clock_is_said_by_what_was_done_to_it() {
    let clock = |own: u64, pins: &[i64]| Clock {
        stretch: Ratio::new(1_000_000, own).unwrap(),
        pins: pins.to_vec(),
    };
    let with = |clock: Option<Clock>| {
        let mut stand = setup();
        stand.heads[1].clock = clock;
        stand
    };
    let (free, held) = (with(None), with(Some(clock(1_000_000, &[5]))));
    let stretched = with(Some(clock(1_000_001, &[5, 9])));
    let says = |was: &SetupStand, is: &SetupStand| {
        let said = setup_said(was, is, (|_| String::new(), |_, own| own));
        said.unwrap().says.english()
    };
    assert_eq!(says(&free, &held), "recording held");
    assert_eq!(says(&held, &stretched), "recording stretched");
    assert_eq!(says(&stretched, &free), "recording let go");
}

#[test]
fn a_trim_says_what_is_gone_and_shows_the_cut_where_the_channel_lies() {
    let trimmed = |was: Option<Range<i64>>, is: Range<i64>| {
        let mut before = setup();
        before.rows[0].keep = was;
        setup_became(&before, |s| s.rows[0].keep = Some(is)).unwrap()
    };
    let cut = |said: &Said| (said.away.clone(), said.back.clone());
    let less = Some("Trimmed: D0".to_owned());
    let start = trimmed(None, 10..90);
    assert_eq!(cut(&start), (less.clone(), Some(Sight::Tick(0, 110))));
    let end = trimmed(Some(10..95), 10..90);
    assert_eq!(cut(&end), (less, Some(Sight::Tick(0, 190))));
    // Giving some back takes nothing away.
    let more = trimmed(Some(10..90), 5..90);
    assert_eq!(cut(&more), (None, Some(Sight::Channel(0))));
    let other = setup_became(&setup(), |s| s.rows[1].keep = Some(10..90)).unwrap();
    assert_eq!(other.away.as_deref(), Some("Trimmed: SDA"));
    let both = setup_became(&setup(), |s| {
        s.rows.iter_mut().for_each(|r| r.keep = Some(10..90));
    });
    let both = both.unwrap();
    assert_eq!(both.says.english(), "channels trimmed");
    assert_eq!(both.away.as_deref(), Some("Trimmed: 2 channels"));
}
