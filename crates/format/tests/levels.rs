//! A digital channel's `levels`, the claim of what it was worked out from: through the declaration
//! and the footer, in the version a recording states, and through every tool that writes one again.

use escapement_tickwave_format::bundle::bundle;
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::header::{Derived, Header};
use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Digital, Levels, Ratio, Recording, Samples, Shaping, Source,
    SourceFormat,
};
use escapement_tickwave_format::reader::{Event, Reader};
use escapement_tickwave_format::recut::Recutter;
use escapement_tickwave_format::repair::repair;
use escapement_tickwave_format::verify::verify;
use escapement_tickwave_format::writer::{WriteOptions, Writer};

mod common;
use common::with_header_text;

fn levels(of: &str, low: &str, high: &str) -> Shaping {
    Shaping::default().with_levels(Some(Levels {
        of: of.into(),
        low: low.into(),
        high: high.into(),
    }))
}

/// RX, stating `shaping`, beside V and a difference of it.
fn recording(shaping: Shaping) -> Recording {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let channel = |name: &str, shaping, data| Channel {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        data,
        shaping,
    };
    let rx = Digital {
        initial: false,
        end: 1_000,
        count: 90,
        edges: Box::new((1..91).map(|k| k * 10)),
        gaps: Vec::new(),
    };
    let v = Analog {
        unit: "V".into(),
        first: 0,
        phase: None,
        period: Ratio::integer(10).unwrap(),
        count: 100,
        breaks: Vec::new(),
        lost_before: 0,
        lost_after: 0,
        significant: None,
        samples: Samples::F32(Box::new((0..100).map(|k| f32::from(k as u8 % 2) * 3.0))),
    };
    Recording {
        timebase,
        length: 1_000,
        channels: vec![
            channel("RX", shaping, ChannelData::Digital(rx)),
            channel("V", Shaping::default(), ChannelData::Analog(v)),
        ],
        derived: vec![Derived::subtract("D", "V", "V", "V")],
        sources: vec![Source::new(SourceFormat::Vcd, timebase)],
    }
}

fn file(shaping: Shaping) -> Vec<u8> {
    encode(recording(shaping), &Options::default()).unwrap()
}

/// What `file` says of RX, in its declaration and in its footer.
fn stated(file: &[u8]) -> [Shaping; 2] {
    let mut reader = Reader::default();
    reader.feed(file);
    let Some(Event::Declaration(mut d)) = reader.next_event().unwrap() else {
        panic!("the declaration comes first");
    };
    while reader.next_event().unwrap().is_some() {}
    let mut footer = Footer::parse_file(file).unwrap().header;
    [
        d.channels.swap_remove(0).shaping,
        footer.channels.swap_remove(0).shaping,
    ]
}

/// The minor versions `file`'s preamble and trailer state.
fn minors(file: &[u8]) -> [u8; 2] {
    [file[10], file[file.len() - 24 + 14]]
}

fn header(file: &[u8]) -> Header {
    Footer::parse_file(file).unwrap().header
}

#[test]
fn levels_are_stated_as_written_and_are_never_content() {
    let plain = file(Shaping::default());
    let has = file(levels("V", "0.80", "2"));
    assert_eq!(stated(&has), [(); 2].map(|()| levels("V", "0.80", "2")));
    let json = serde_json::to_string(&header(&has).channels[0]).unwrap();
    let want = r#""levels":{"of":"V","low":"0.80","high":"2"}"#;
    assert!(json.contains(want), "{json}");
    assert_eq!(header(&has).content_id, header(&plain).content_id);
    assert_eq!((minors(&has), minors(&plain)), ([2, 2], [0, 0]));
}

#[test]
fn a_recording_written_again_keeps_them() {
    let of = || levels("D", "-1.5", "-1.5");
    let whole = file(of());
    let footer = Footer::parse_file(&whole).unwrap();
    let bundled = bundle(&whole, &footer, Default::default(), 3).unwrap();
    let mut r = Recutter::new(WriteOptions::default());
    r.feed(&whole).unwrap();
    let mut recut = r.take_output();
    recut.extend(r.finish().unwrap().tail);
    let cut = &whole[..footer.trailer.footer_offset as usize];
    let tail = repair(cut, 3).unwrap();
    let mut repaired = cut[..tail.keep as usize].to_vec();
    repaired.extend(&tail.tail);
    for (what, again) in [
        ("bundled", bundled),
        ("re-cut", recut),
        ("repaired", repaired),
    ] {
        assert_eq!(stated(&again), [of(), of()], "{what}");
        assert_eq!(minors(&again), [2, 2], "{what}");
        verify(&again[..], recording(of())).unwrap();
        let other = verify(&again[..], recording(levels("V", "-1.5", "-1.5")));
        let why = "channel RX: the offset, the kept span or the levels differ";
        assert!(other.unwrap_err().to_string().contains(why), "{what}");
    }
}

#[test]
fn levels_that_say_nothing_are_refused() {
    let has = file(levels("V", "0.8", "2"));
    let stating = |levels: &str| {
        with_header_text(&has, |h| {
            h.replace(r#"{"of":"V","low":"0.8","high":"2"}"#, levels)
        })
    };
    for (stated, why) in [
        (r#"{"of":"W","low":"1","high":"2"}"#, "of W, no analog"),
        (r#"{"of":"RX","low":"1","high":"2"}"#, "of RX, no analog"),
        (r#"{"of":"V","low":"2.1","high":"2"}"#, "2.1 to 2"),
        (r#"{"of":"V","low":"1e0","high":"2"}"#, "1e0 to 2"),
        (r#"{"of":"V","low":"","high":"2"}"#, " to 2"),
        (r#"{"of":"V","low":"1","high":"inf"}"#, "1 to inf"),
        (r#"{"of":"V","low":"1","high":"2 V"}"#, "1 to 2 V"),
        (r#"{"of":"V","low":"1","high":".5"}"#, "1 to .5"),
        (r#"{"of":"V","low":1,"high":"2"}"#, "channel RX's `levels`"),
        (r#"{"of":"V","low":"1"}"#, "channel RX's `levels`"),
    ] {
        let err = Footer::parse_file(&stating(stated)).expect_err(stated);
        assert!(err.to_string().contains(why), "{stated}: {err}");
    }
    let past = format!(r#"{{"of":"V","low":"1","high":"{}"}}"#, "9".repeat(400));
    Footer::parse_file(&stating(&past)).expect_err("past an f64");
    // One this version doesn't read, or that isn't its to judge.
    for taken in [
        r#"{"of":"V","low":"2","high":"2.0"}"#,
        r#"{"of":"D","low":"-0.8","high":"2","least":"1 us"}"#,
    ] {
        Footer::parse_file(&stating(taken)).expect(taken);
    }
    let mut declared = Footer::parse_file(&has).unwrap().header.declaration();
    declared.channels[0].shaping = levels("RX", "1", "2");
    let err = Writer::new(declared, WriteOptions::default()).err();
    assert!(err.unwrap().to_string().contains("of RX, no analog"));
}

/// A channel of a kind this version doesn't know may be one a later version works edges out from,
/// and what such an entry calls `levels` isn't this version's to read.
#[test]
fn a_kind_this_version_doesnt_know_is_left_to_the_version_that_does() {
    let later = |h: &str| {
        let at = h.find(r#"{"name":"V""#).unwrap();
        let (before, v) = h.split_at(at);
        let v = v.replacen(r#""kind":"analog""#, r#""kind":"complex","levels":7"#, 1);
        format!("{before}{v}").replace(r#""levels":{"of":"D""#, r#""levels":{"of":"V""#)
    };
    let has = with_header_text(&file(levels("D", "1", "2")), later);
    let header = header(&has);
    assert_eq!(header.channels[0].shaping, levels("V", "1", "2"));
    assert_eq!(header.channels[1].shaping, Shaping::default());
}
