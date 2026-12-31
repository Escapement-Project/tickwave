//! The figure beside each row's small trace in a host's window: a sum that takes long, over a file
//! whose reads are held. What the figures are is held to in
//! crates/viewer/src/capture/tests/figured.rs.

use std::time::Duration;

use egui::Key;
use egui::Rect;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable as _;
use escapement_tickwave_view::format::encode::{Options, encode};
use escapement_tickwave_view::format::header::{Exact, IntCoding};
use escapement_tickwave_view::format::model::{
    self, Analog, Channel, ChannelData, Digital, Ratio, Samples, Shaping, Source, SourceFormat,
};

use super::super::{Gate, Opens};
use super::pairs::{H, heard, rows, steps_for, tally, timed, waits};
use super::shelf::TIMING;

const PAIRS: i64 = 2_000;
/// The one that comes to twice as much.
const MOST: i64 = 1_500;
/// What they come to: 2,001 times 10 µs at 1 mA.
const ALL: &str = "20.01 µC";
/// How long nothing has to happen that must not.
const STILL: Duration = Duration::from_millis(100);

/// CLK, which rises each 10 µs from 100 µs on, and I, 1 mA but for one period.
fn clocked() -> Vec<u8> {
    let mhz = Ratio::integer(1_000_000).unwrap();
    let length = 100 + 10 * (PAIRS + 1);
    let edges = (0..=PAIRS).flat_map(|k| [100 + 10 * k, 105 + 10 * k]);
    let clock = Digital {
        initial: false,
        end: length,
        count: 2 * (PAIRS as u64 + 1),
        edges: Box::new(edges),
        gaps: vec![],
    };
    let most = 100 + 10 * MOST..110 + 10 * MOST;
    let current = (0..length).map(move |t| if most.contains(&t) { 20 } else { 10 });
    let coding = IntCoding::new(16, true).with_scale(Exact::new(1, 10_000));
    let current = Analog {
        unit: "A".into(),
        first: 0,
        phase: None,
        period: Ratio::integer(1).unwrap(),
        count: length as u64,
        breaks: vec![],
        lost_before: 0,
        lost_after: 0,
        significant: None,
        samples: Samples::I64(coding, Box::new(current)),
    };
    let channel = |name: &str, data| Channel {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        data,
        shaping: Shaping::default(),
    };
    let recording = model::Recording {
        timebase: mhz,
        length,
        channels: vec![
            channel("CLK", ChannelData::Digital(clock)),
            channel("I", ChannelData::Analog(current)),
        ],
        derived: vec![],
        sources: vec![Source::new(SourceFormat::Other("figure-test".into()), mhz)],
    };
    encode(recording, &Options::default()).unwrap()
}

fn takes(h: &mut H, now: &str, then: &str) {
    h.get_by_label(now).click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, then).click();
    h.run_steps(3);
}

/// The periods with their charge as the figure, all of those in sight read, and the sum held somewhere in
/// its first hundred reads.
fn held() -> (H, Opens) {
    let (mut h, gate) = timed(clocked());
    h.get_by_label(TIMING).click();
    waits(&mut h, "all of them", |h| tally(h) == "all 2,000");
    takes(&mut h, "Channel: CLK", "I");
    waits(&mut h, "what I reads", |h| {
        rows(h).iter().all(|row| row.ends_with("1.0 mA"))
    });
    gate.0.close();
    takes(&mut h, "Figure: as it starts", "charge");
    waits(&mut h, "the first row", |_| gate.0.holding() > 0);
    steps_for(&mut h, STILL);
    assert_eq!(gate.0.holding(), 1, "no sum is read beside it");
    let charged = |h: &H| rows(h).iter().all(|row| row.ends_with("10.00 nC"));
    waits(&mut h, "the rows in sight", |h| {
        if !charged(h) {
            gate.0.pass(1);
        }
        charged(h)
    });
    gate.0.pass(100);
    let past = |gate: &Gate| gate.left() == Some(0) && gate.holding() > 0;
    waits(&mut h, "the sum held", |_| past(&gate.0));
    assert_eq!(sum(&h).as_deref(), Some("…"));
    (h, gate)
}

/// Of the reads let through, as many as there are pairs, only what the rows in sight take went.
#[track_caller]
fn adds_nothing(gate: &Opens, way: &str) {
    let left = gate.0.left().unwrap();
    assert!(left > PAIRS as u64 - 100, "{way}: {left}");
}

/// What the rows come to together.
fn sum(h: &H) -> Option<String> {
    let is = |says: &String| says == "…" || says.ends_with("µC") && !says.contains("  ");
    heard(h).into_iter().find(is)
}

/// Where what is over the rows stands: the figure's name and the traces' channel.
fn places(h: &H) -> [Rect; 2] {
    ["Figure: charge", "Channel: I"].map(|name| h.get_by_label(name).rect())
}

/// Until it is read it is an ellipsis, in the room that it takes itself, and rows asked for in its order
/// stand in order of time. Escape stops it, though not the rows, and Read on takes it to its end.
#[test]
fn a_long_sum_comes_after_the_rows_and_can_be_stopped() {
    let (mut h, gate) = held();
    takes(&mut h, "Order: In order of time", "Most charge first");
    assert!(rows(&h)[0].starts_with("100 µs"), "{:?}", rows(&h));
    waits(&mut h, "Stop", |h| h.query_by_label("Stop").is_some());
    let was = places(&h);
    h.get_by_role(Role::ListBox).focus();
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Read on").is_some(), "{:#?}", heard(&h));
    assert!(h.state().shelf.focused(), "in the list still");

    gate.0.pass(PAIRS as u64);
    h.key_press(Key::End);
    waits(&mut h, "the last rows'", |h| {
        let rows = rows(h);
        let last = rows.last().unwrap();
        last.starts_with("20.090 ms") && last.ends_with("10.00 nC")
    });
    steps_for(&mut h, STILL);
    adds_nothing(&gate, "stopped");
    assert_eq!(sum(&h).as_deref(), Some("…"));
    gate.0.open();
    assert!(h.query_by_label("Read on").is_some());
    h.get_by_label("Read on").click();
    waits(&mut h, "the sum", |h| sum(h).as_deref() == Some(ALL));
    assert!(h.query_by_label("Read on").is_none() && h.query_by_label("Stop").is_none());
    assert_eq!(places(&h), was);
    waits(&mut h, "the most first", |h| {
        rows(h)[0].starts_with("15.100 ms") && rows(h)[0].ends_with("20.00 nC")
    });
}

/// Once the figure is another or the list is shut, the sum reads no further.
#[test]
fn nothing_is_added_up_that_nobody_sees() {
    type Way = (&'static str, fn(&mut H));
    let ways: [Way; 3] = [
        ("shut", |h| h.get_by_label(TIMING).click()),
        ("as it starts", |h| {
            takes(h, "Figure: charge", "as it starts")
        }),
        ("a wire", |h| takes(h, "Channel: I", "CLK")),
    ];
    for (way, does) in ways {
        let (mut h, gate) = held();
        does(&mut h);
        h.run_steps(3);
        gate.0.pass(PAIRS as u64);
        steps_for(&mut h, STILL);
        adds_nothing(&gate, way);
    }
}

/// A read that fails is made again: the sum waits meanwhile, and has each pair once.
#[test]
fn a_sum_goes_on_once_the_file_can_be_read() {
    let (mut h, gate) = held();
    gate.0.fail(true);
    gate.0.open();
    waits(&mut h, "a read failed", |_| gate.0.failed() > 0);
    steps_for(&mut h, STILL);
    assert_eq!(sum(&h).as_deref(), Some("…"));
    gate.0.fail(false);
    waits(&mut h, "the sum", |h| sum(h).as_deref() == Some(ALL));
}

/// What is copied waits for the figure of every row, and the button that asked for it takes that back.
#[test]
fn a_copy_that_waits_for_its_figures_can_be_stopped() {
    let (mut h, gate) = held();
    h.get_by_label("Copy what it shows").click();
    waits(&mut h, "the figures asked for", |h| {
        h.query_by_label("Stop copying").is_some()
    });
    h.get_by_label("Stop copying").click();
    h.run_steps(3);
    gate.0.open();
    waits(&mut h, "the sum", |h| {
        assert!(h.output().platform_output.commands.is_empty(), "a copy");
        sum(h).as_deref() == Some(ALL)
    });
    h.get_by_label("Copy what it shows").click();
    let mut copied = None;
    waits(&mut h, "a copy", |h| {
        let commands = &h.output().platform_output.commands;
        copied = commands.iter().find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        });
        copied.is_some()
    });
    let copied = copied.unwrap();
    assert_eq!(copied.lines().count() as i64, 1 + PAIRS);
    assert!(copied.lines().all(|line| line.split('\t').count() == 3 + 1));
}
