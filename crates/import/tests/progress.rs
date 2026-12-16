//! An Encode pass's total, which `Progress::start` gives, is the items it writes, as the recording's
//! header counts them, and at least what its steps report, which come a run of 65,536 at a time: a
//! conversion's, a channel of it cut, and a merge's, its channels copied, encoded again for a gap,
//! and cut, each with many edges.

use std::io::Cursor;
use std::sync::{Arc, Mutex};

use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::header::{ChannelKind, Header};
use escapement_tickwave_format::model::{
    Channel, ChannelData, Digital, Gap, Ratio, Recording, Shaping, Source, SourceFormat,
};
use escapement_tickwave_import::capture::Capture;
use escapement_tickwave_import::convert::{Pass, Progress, Settings, Step};
use escapement_tickwave_import::input;
use escapement_tickwave_import::merge::{self, Input, InputSettings};

mod common;

/// A pass: its label, its total, and the items its steps reported.
struct Counted {
    label: String,
    total: u64,
    taken: Arc<Mutex<u64>>,
}

/// Each pass started.
#[derive(Default)]
struct Counting(Mutex<Vec<Counted>>);

impl Progress for Counting {
    fn start(&self, pass: Pass<'_>, total: u64) -> Step {
        let taken = Arc::new(Mutex::new(0));
        self.0.lock().unwrap().push(Counted {
            label: format!("{pass:?}"),
            total,
            taken: Arc::clone(&taken),
        });
        Arc::new(move |n| *taken.lock().unwrap() += n)
    }
}

impl Counting {
    /// Each pass's label, total and the items reported.
    fn passes(&self) -> Vec<(String, u64, u64)> {
        (self.0.lock().unwrap().iter())
            .map(|c| (c.label.clone(), c.total, *c.taken.lock().unwrap()))
            .collect()
    }
}

/// The items `header`'s channels hold: each digital channel's edges and analog channel's samples.
fn items(header: &Header) -> u64 {
    (header.channels.iter())
        .map(|c| match &c.data {
            ChannelKind::Digital { edges, .. } => *edges,
            ChannelKind::Analog { count, .. } => *count,
            _ => 0,
        })
        .sum()
}

fn digital(name: &str, n: usize, gaps: Vec<Gap>, end: i64) -> Channel {
    let edges: Vec<i64> = (1..=n as i64).map(|i| i * 5 + i % 3).collect();
    Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data: ChannelData::Digital(Digital {
            initial: false,
            end,
            count: edges.len() as u64,
            edges: Box::new(edges.into_iter()),
            gaps,
        }),
        shaping: Shaping::default(),
    }
}

fn file(channels: Vec<Channel>, length: i64) -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let recording = Recording {
        timebase,
        length,
        channels,
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Other("test".into()), timebase)],
    };
    encode(recording, &Options::default()).unwrap()
}

/// A merge's Encode pass, A copied, B encoded again for its gap, and C cut to a span: its total is
/// the merged recording's edges, over 200,000, and at least those its steps reported.
#[test]
fn a_merges_encode_total_is_the_items_it_writes() {
    const N: usize = 100_000;
    let length = (N as i64) * 6 + 10;
    let x = file(
        vec![
            digital("A", N, Vec::new(), length),
            digital(
                "B",
                N,
                vec![Gap {
                    from: length - 6,
                    to: length - 3,
                    level: false,
                }],
                length,
            ),
        ],
        length,
    );
    let y = file(vec![digital("C", N, Vec::new(), length)], length);
    let open = || {
        Ok(vec![
            Input::read(Arc::new(x.clone()), "x")?,
            Input::read(Arc::new(y.clone()), "y")?,
        ])
    };
    let settings = merge::Settings {
        inputs: vec![InputSettings::default(), InputSettings::default()],
        keeps: vec![("C".into(), Some("100".into()), Some("200000".into()))],
        level: 1,
        ..merge::Settings::default()
    };
    let progress = Counting::default();
    let merged = merge::merge(&open, &settings, &progress, &mut Cursor::new(Vec::new())).unwrap();
    let passes = progress.passes();
    let (_, total, taken) = passes.iter().find(|(l, ..)| l == "Encode").unwrap();
    assert!(*taken > N as u64, "{passes:?}");
    assert!(*total > 2 * N as u64, "{passes:?}");
    assert_eq!(*total, items(&merged.header), "{passes:?}");
    assert!(total >= taken, "{passes:?}");
}

/// A conversion's Encode pass with a channel cut: its total is the recording's items, the edges kept
/// of the one cut.
#[test]
fn a_conversions_encode_total_is_the_items_it_writes_with_a_channel_cut() {
    let path = common::testdata("demo-logic.sr");
    let capture = Capture::Sigrok {
        name: "demo-logic.sr".into(),
        input: input::map(&path).unwrap(),
    };
    let first = capture.describe().unwrap().channels[0].name.clone();
    let settings = Settings {
        keeps: vec![(first, Some("100".into()), Some("4000".into()))],
        ..Settings::default()
    };
    let progress = Counting::default();
    let converted = (capture.convert(
        &[],
        None,
        &settings,
        &progress,
        &mut Cursor::new(Vec::new()),
    ))
    .unwrap();
    let passes = progress.passes();
    let (_, total, taken) = passes.iter().find(|(l, ..)| l == "Encode").unwrap();
    assert!(*total > 0, "{passes:?}");
    assert_eq!(*total, items(&converted.header), "{passes:?}");
    assert!(total >= taken, "{passes:?}");
}
