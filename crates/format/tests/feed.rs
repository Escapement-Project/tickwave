//! The encoder's rounds (`encode::feed`): what a channel holds goes in before one tick at a time,
//! and each round gets further whatever the channel's items are.

use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::model::{
    Channel, ChannelData, Digital, Gap, Ratio, Recording, Source, SourceFormat,
};
use escapement_tickwave_format::verify::verify;

/// One digital channel over `length` ticks.
fn one(length: i64, edges: Vec<i64>, gaps: Vec<Gap>) -> Recording {
    let rate = Ratio::integer(1000).unwrap();
    let digital = Digital {
        initial: false,
        end: length,
        count: edges.len() as u64,
        edges: Box::new(edges.into_iter()),
        gaps,
    };
    Recording {
        timebase: rate,
        length,
        channels: vec![Channel {
            name: "D".into(),
            source_name: "d".into(),
            source: 0,
            data: ChannelData::Digital(digital),
            shaping: Default::default(),
        }],
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Other("t".into()), rate)],
    }
}

fn options() -> Options {
    let mut options = Options::default();
    options.level = 1;
    options.block_bytes = 4096;
    options
}

/// More than a channel gives in a round, and more gaps than a writer holds without a promise.
const MANY: i64 = 300_000;

fn gaps() -> impl DoubleEndedIterator<Item = Gap> {
    (0..MANY).map(|k| Gap {
        from: 4 * k + 2,
        to: 4 * k + 3,
        level: false,
    })
}

#[test]
fn more_edges_on_one_tick_than_a_round_holds_go_in() {
    let edges = || [vec![3], vec![5; MANY as usize], vec![8]].concat();
    let file = encode(one(10, edges(), Vec::new()), &options()).unwrap();
    verify(&file[..], one(10, edges(), Vec::new())).unwrap();
}

#[test]
fn more_gaps_than_a_round_gives_go_in_among_the_edges_or_alone() {
    for edges in [Vec::new(), (0..MANY).map(|k| 4 * k + 1).collect()] {
        let recording = || one(4 * MANY, edges.clone(), gaps().collect());
        let file = encode(recording(), &options()).unwrap();
        verify(&file[..], recording()).unwrap();
    }
}

#[test]
fn many_gaps_out_of_order_are_refused() {
    let backwards = one(4 * MANY, Vec::new(), gaps().rev().collect());
    assert_eq!(
        encode(backwards, &options()).unwrap_err().to_string(),
        "D: a gap from 1199994 does not lie past the channel's last edge or gap, 1199999"
    );
}
