use std::path::PathBuf;
use std::sync::Arc;

use escapement_tickwave_view::Cache;
use escapement_tickwave_view::format::encode::{Options, encode};
use escapement_tickwave_view::format::model;

use super::*;

static GO: AtomicBool = AtomicBool::new(false);
const ALL: Range<i64> = i64::MIN..i64::MAX;

fn open(name: &str) -> Recording {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/fixtures")
        .join(name);
    let bytes = std::fs::read(path).unwrap();
    Recording::open(Arc::new(bytes), Cache::new(16 << 20)).unwrap()
}

/// `between`, of a wire that keeps everything and has something there.
fn does(recording: &Recording, channel: usize, span: &Range<i64>, falls: bool) -> Between {
    let read = between(recording, channel, (span, &ALL), falls, &GO);
    read.unwrap().unwrap()
}

/// What `between` should give of a wire's periods, told by looking at each edge's place among all
/// the others: how many edges start one, how many periods, the least and the greatest, and the
/// source ticks where the first of each starts.
fn looked_at(
    recording: &Recording,
    channel: usize,
    span: &Range<i64>,
    falls: bool,
) -> (u64, Vec<(i64, i64)>) {
    let all = recording
        .source_edges(channel, span.start..span.end + 1, &GO)
        .unwrap();
    let within = recording.source_edges(channel, span.clone(), &GO).unwrap();
    let before = |t: i64| {
        let gap = all.gap_ends.iter().rfind(|(end, _)| *end <= t);
        let since = (all.ticks.iter())
            .filter(|u| **u < t && gap.is_none_or(|(end, _)| *u >= end))
            .count();
        gap.map_or(all.level, |(_, level)| *level) ^ (since % 2 == 1)
    };
    let starts: Vec<i64> = (all.ticks.iter().copied())
        .filter(|t| before(*t) == falls)
        .collect();
    let counted = starts.iter().filter(|t| within.ticks.contains(t)).count();
    let periods = (starts.windows(2))
        .filter(|w| !(all.gap_ends.iter()).any(|(end, _)| *end > w[0] && *end <= w[1]))
        .map(|w| (w[1] - w[0], w[0]))
        .collect();
    (counted as u64, periods)
}

/// Holds every span between two of `places` to `looked_at`, whole and in parts of three edges, and
/// from rise to rise to the core's own figures. How many periods there were.
fn holds(recording: &Recording, channel: usize, places: &[i64]) -> u64 {
    let map = recording.mapping(channel).unwrap();
    let mut periods = 0;
    for (n, &start) in places.iter().enumerate() {
        for &end in &places[n + 1..] {
            for falls in [false, true] {
                let at = format!("{start}..{end}, from falls {falls}");
                let got = between(recording, channel, (&(start..end), &ALL), falls, &GO).unwrap();
                let from = recording.known(channel).unwrap().start();
                assert_eq!(got.is_none(), end <= from, "{at}: known from {from}");
                let Some(got) = got else { continue };
                let (starts, all) = looked_at(recording, channel, &(start..end), falls);
                assert_eq!(got.starts, starts, "{at}");
                let place = |(lasts, from): (i64, i64)| {
                    map.axis_saturating(from)..map.axis_saturating(from + lasts)
                };
                let first = |of: Option<i64>| {
                    let of = of?;
                    all.iter().copied().find(|p| p.0 == of).map(place)
                };
                let (least, most) = (all.iter().map(|p| p.0).min(), all.iter().map(|p| p.0).max());
                assert_eq!(got.shortest, first(least), "{at}: the shortest");
                assert_eq!(got.longest, first(most), "{at}: the longest");
                let stats = got.periods;
                assert_eq!(stats.map_or(0, |s| s.count), all.len() as u64, "{at}");
                assert_eq!(stats.map(|s| s.source_min), least, "{at}");
                assert_eq!(stats.map(|s| s.source_max), most, "{at}");
                if !falls {
                    let core = recording.periods(channel, start..end + 1, &GO).unwrap();
                    assert_eq!(stats, core.stats, "{at}");
                    let edges = recording.edge_count(channel, start, end, &GO).unwrap();
                    assert_eq!(got.edges, edges, "{at}");
                }
                let parts = in_parts(recording, channel, (&(start..end), &ALL), falls, (3, &GO));
                assert_eq!(
                    parts.unwrap().unwrap(),
                    got,
                    "{at}: in parts of three edges"
                );
                periods += all.len() as u64;
            }
        }
    }
    periods
}

/// Places on a rise, on a fall, between two edges, and at a gap's ends.
#[test]
fn a_stretchs_periods_start_at_its_rises_or_its_falls_and_one_ends_on_its_end() {
    let gap = open("middle-gap.tickwave");
    let places = [
        0, 580_000, 585_000, 590_000, 599_000, 601_000, 700_000, 705_000, 710_000, 720_000,
    ];
    assert!(holds(&gap, 0, &places) > 0);
    let leading = open("leading-gap.tickwave");
    let places = [0, 300_000, 400_000, 405_000, 412_000, 422_000];
    assert!(holds(&leading, 0, &places) > 0);
    let paged = open("paged-gaps.tickwave");
    assert!(holds(&paged, 0, &[0, 12_345, 100_000, 251_000]) > 0);
}

/// One channel moved, and one whose source's ticks aren't the recording's.
#[test]
fn a_periods_place_is_on_the_axis() {
    let gap = open("middle-gap.tickwave").moved(&[(0, 7_000)]).unwrap();
    assert!(holds(&gap, 0, &[7_000, 587_000, 592_000, 712_000]) > 0);
    let span = 7_000..200_000;
    let got = does(&gap, 0, &span, false);
    let unmoved = open("middle-gap.tickwave");
    let was = does(&unmoved, 0, &(0..193_000), false);
    let by = |at: Option<Range<i64>>| at.map(|at| at.start + 7_000..at.end + 7_000);
    assert_eq!(got.longest, by(was.longest));
}

/// A wire without an edge stays at its level where all of the stretch is known, and nowhere else.
#[test]
fn a_wire_stays_at_its_level_only_where_it_is_known() {
    let gap = open("middle-gap.tickwave");
    let stays = |channel, span: Range<i64>| does(&gap, channel, &span, false).stays;
    assert_eq!(stays(1, 395_000..700_000), Some(false));
    assert_eq!(stays(0, 600_001..611_999), None, "in a gap");
    let end = gap.length();
    assert_eq!(stays(1, end - 10..end), Some(false));
    assert_eq!(stays(1, end - 10..end + 1), None, "past its end");
}

/// A clock of 10 ticks whose last change is on the recording's last tick, as a capture converted from
/// text ends: that edge is counted once, and ends no period of its own.
#[test]
fn an_edge_on_the_last_tick_is_counted_once() {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let edges: Vec<i64> = (1..=20).map(|k| 5 * k - 1).collect();
    let digital = model::Digital {
        initial: false,
        end: 100,
        count: edges.len() as u64,
        edges: Box::new(edges.clone().into_iter()),
        gaps: Vec::new(),
    };
    let wire = model::Channel {
        name: "CLK".into(),
        source_name: "CLK".into(),
        source: 0,
        data: model::ChannelData::Digital(digital),
        shaping: model::Shaping::default(),
    };
    let recording = model::Recording {
        timebase,
        length: 100,
        channels: vec![wire],
        derived: Vec::new(),
        sources: vec![model::Source::new(
            model::SourceFormat::Other("test".into()),
            timebase,
        )],
    };
    let bytes = encode(recording, &Options::default()).unwrap();
    let recording = Recording::open(Arc::new(bytes), Cache::new(1 << 20)).unwrap();
    for (recording, by) in [(&recording, 0), (&recording.moved(&[(0, 7)]).unwrap(), 7)] {
        for from in [0, 42] {
            for to in [99, 100, 150] {
                let within = edges.iter().filter(|&&t| from <= t && t < to).count() as u64;
                let got = does(recording, 0, &(from + by..to + by), false);
                assert_eq!(got.edges, within, "{from}..{to}, moved {by}");
                let periods = got.periods.unwrap();
                let all = (periods.source_min, periods.source_max);
                assert_eq!(all, (10, 10), "{from}..{to}, moved {by}");
            }
        }
    }
}
