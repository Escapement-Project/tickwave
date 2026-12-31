//! What the rows say of what is read of their channels, the room their columns hold for it, and the
//! table a copy takes: the cases of web/test/measure-rows.test.ts.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::probe::PulseFigures;
use escapement_tickwave_view::readouts::PeriodStats;
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{Cache, ChannelInfo, Recording, Resolution};

use super::cells::*;
use super::copy::{self, Ends, Row};
use super::cycles::{Between, between};
use super::read::{at_cursors, first_at, totals};

static GO: AtomicBool = AtomicBool::new(false);
const ALL: Range<i64> = i64::MIN..i64::MAX;

fn open(name: &str) -> Recording {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/fixtures")
        .join(name);
    let bytes = std::fs::read(path).unwrap();
    Recording::open(Arc::new(bytes), Cache::new(16 << 20)).unwrap()
}

fn plain(s: &str) -> String {
    s.replace('\u{a0}', " ")
}

fn says(cells: &[Cell]) -> String {
    let says: Vec<String> = (cells.iter())
        .filter(|c| !c.says.is_empty())
        .map(|c| plain(c.says.english()))
        .collect();
    says.join(" | ")
}

/// What each row of a recording says from `a` to `b`, or at `a` alone. An analog row ends with how
/// many samples its mean is of, a wire's leaves out how many rises there are.
fn rows(name: &str, a: i64, b: Option<i64>) -> Vec<String> {
    let recording = open(name);
    let timebase = recording.timebase();
    let mut channels: Vec<_> = recording.channels().iter().enumerate().collect();
    channels.sort_by_key(|(_, c)| is_wire(c));
    let row = |(n, c): (usize, &ChannelInfo)| {
        let read = at_cursors(&recording, n, ((a, b), &ALL), false, &GO).unwrap();
        let of = b
            .filter(|_| !is_wire(c))
            .map(|b| totals(&recording, n, &(a..b), &GO).map_err(|e| e.to_string()));
        let row = (Some(&read), of.as_ref());
        let mut cells = cells(c, row, (b.is_some(), false), timebase);
        let mut also = note(c, Some(&read));
        if let Some(title) = cells
            .get(4)
            .and_then(|c| c.title.clone().filter(|_| of.is_some()))
        {
            also = title;
        }
        if is_wire(c) && b.is_some() && cells.len() > 1 {
            cells.remove(1);
        }
        let also = if also.is_empty() {
            also
        } else {
            format!(", {also}")
        };
        format!("{}: {}{also}", c.name, says(&cells))
    };
    channels.into_iter().map(row).collect()
}

/// The page's own cases, whose figures are those of the readout both lists took the place of.
#[test]
fn the_rows_say_what_the_page_says_over_the_same_stretches() {
    assert_eq!(
        rows("energy.tickwave", 0, Some(2_879_999)),
        [
            "V: 3.300 V | – | 3.285 V | 3.302 V | 3.293 V, of 2,600 samples",
            "I: 1.000 mA | – | 1.000 mA | 1.751 mA | 1.375 mA | 35.76 µC, of 2,600 samples",
            "P: 3.300 mW | – | 3.300 mW | 5.756 mW | 4.529 mW | 117.7 µJ, of 2,600 samples",
            "range: 3 | 16.87500 ms | 16.87500 ms | 16.87500 ms | 59.25926 Hz",
            "under_range: 4 | 14.58500 ms | 14.58500 ms | 14.58500 ms | 68.56359 Hz",
            "DIO0: 8 | 1.04167 ms | 1.04167 ms | 4.16667 ms | 384.0000 Hz, 1 gap in span",
        ]
    );
    assert_eq!(
        rows("middle-gap.tickwave", 395_000, Some(700_000)),
        [
            "A: 40 | 10.000 µs | 10.000 µs | 10.000 µs | 100.0000 kHz, 1 gap in span",
            "B: stays low",
        ]
    );
    let inside = rows("middle-gap.tickwave", 600_001, Some(611_999));
    assert_eq!(
        inside[0],
        "A: 0 | fewer than two rising edges, 1 gap in span"
    );
    let alone = rows("middle-gap.tickwave", 600_001, None);
    assert_eq!(alone[0], "A: not recorded here");
    assert_eq!(
        rows("paged-gaps.tickwave", 0, Some(999_999)),
        [
            "A: 498 | 4.000 µs | 4.000 µs | 4.000 µs | 250.00 kHz, 100 gaps in span",
            "B: 2 | fewer than two rising edges",
        ]
    );
}

/// At one cursor, what is cut there reads as nothing recorded does, and what is kept as it did.
#[test]
fn a_cursor_reads_nothing_where_the_channel_is_cut() {
    let recording = open("energy.tickwave");
    let read = |c, tick, kept| {
        let read = at_cursors(&recording, c, ((tick, None), &kept), false, &GO).unwrap();
        says(&cells(
            &recording.channels()[c],
            (Some(&read), None),
            (false, false),
            recording.timebase(),
        ))
    };
    for (c, nothing) in [(0, "–"), (4, "not recorded here")] {
        let whole = read(c, 500_000, ALL);
        assert_ne!(whole, nothing);
        for (kept, want) in [
            (500_000..600_000, &*whole),
            (400_000..500_000, nothing),
            (500_001..600_000, nothing),
        ] {
            assert_eq!(read(c, 500_000, kept.clone()), want, "{c}, {kept:?}");
        }
    }
}

const TB: Ratio = match Ratio::integer(1_000_000_000) {
    Some(tb) => tb,
    None => unreachable!(),
};

/// A current as its instrument gives it, and channels like it but for `change`.
fn analog(change: impl FnOnce(&mut ChannelInfo)) -> ChannelInfo {
    let energy = open("energy.tickwave");
    let mut channel = energy.channels()[1].clone();
    assert_eq!(channel.unit, "A");
    (channel.resolution, channel.significant) = (None, None);
    change(&mut channel);
    channel
}

fn volts() -> ChannelInfo {
    analog(|c| (c.name, c.unit) = ("V".into(), "V".into()))
}

fn wire() -> ChannelInfo {
    open("middle-gap.tickwave").channels()[0].clone()
}

fn figures(samples: u64, [min, max, mean, integral]: [f64; 4]) -> Result<Totals, String> {
    let some = |v: f64| Some(v).filter(|v| !v.is_nan());
    Ok(Totals {
        samples,
        min: some(min),
        max: some(max),
        mean: some(mean),
        integral: some(integral),
    })
}

const BOTH: (bool, bool) = (true, false);

#[test]
fn a_cell_still_to_come_has_its_place_and_one_there_is_none_of_says_so() {
    let i = analog(|_| {});
    let waits = cells(&i, (None, None), BOTH, TB);
    assert_eq!(says(&waits), "… | … | … | … | … | …");
    let read = Read::Values(vec![Some(0.001), None]);
    let of = figures(5, [f64::NAN, 0.002, 0.0015, 3e-9]);
    let now = cells(&i, (Some(&read), Some(&of)), BOTH, TB);
    assert_eq!(
        says(&now),
        "1.000 mA | – | – | 2.000 mA | 1.500 mA | 3.000 nC"
    );
    // In milliamps the same figures are a thousandth each.
    let milliamps = analog(|c| c.unit = "mA".into());
    let now_in = cells(&milliamps, (Some(&read), Some(&of)), BOTH, TB);
    assert_eq!(now_in[5].says, "3.000\u{a0}pC");

    // There is no going to a least there is none of.
    let goes: Vec<_> = now.iter().map(|c| c.goes).collect();
    assert_eq!(goes, [None, None, None, Some(Goes::Greatest), None, None]);

    // A total stands only where its unit has a name.
    let read = Read::Values(vec![Some(1.0), Some(1.0)]);
    let of = figures(5, [1.0, 1.0, 1.0, 3.0]);
    let v = volts();
    assert_eq!(cells(&v, (Some(&read), Some(&of)), BOTH, TB)[5].says, "");
    assert_eq!(cells(&v, (None, None), BOTH, TB)[5].says, "");
    assert_eq!(analog_heads([&v], true)[5], "");
    assert_eq!(analog_heads([&v, &i], true)[5], "charge");
    assert_eq!(analog_heads([&v, &i], false), ["at A"]);

    let read = Read::Values(vec![Some(0.001), Some(0.0035)]);
    let title = cells(&i, (Some(&read), None), BOTH, TB)[1].title.clone();
    assert_eq!(plain(&title.unwrap()), "Δ 2.500 mA from A");
}

fn did(edges: u64, starts: u64, periods: Option<PeriodStats>) -> Read {
    let recording = open("middle-gap.tickwave");
    let read = between(&recording, 0, (&(0..1), &ALL), false, &GO).unwrap();
    Read::Between(Some(Between {
        edges,
        starts,
        periods,
        stays: None,
        ..read.unwrap()
    }))
}

#[test]
fn periods_from_fall_to_fall_are_named_so() {
    let read = did(3, 1, None);
    let last = |falls| {
        let cells = cells(&wire(), (Some(&read), None), (true, falls), TB);
        cells.last().unwrap().says.clone()
    };
    assert_eq!(digital_heads(false)[1].english(), "rises");
    assert_eq!(last(false), "fewer than two rising edges");
    assert_eq!(digital_heads(true)[1].english(), "falls");
    assert_eq!(last(true), "fewer than two falling edges");
}

/// One period of `n` ticks, `used` of `count` in the clock.
fn periods([least, most]: [i64; 2], (count, used): (u64, u64), span: i64) -> PeriodStats {
    let recording = open("middle-gap.tickwave");
    let stats = recording
        .periods(0, 0..recording.length(), &GO)
        .unwrap()
        .stats;
    let mut stats = stats.unwrap();
    (stats.count, stats.used, stats.runs) = (count, used, 1);
    (stats.source_min, stats.source_max) = (least, most);
    (stats.source_median, stats.source_span) = (Some(least), span);
    stats
}

/// Figures are tabular, so the most characters are the widest: each figure is held by them. Over
/// ticks of 1 ns, of 100 µs and of 100 ms, where a shorter time may have the more digits.
#[test]
fn a_columns_room_holds_every_figure_over_a_stretch_as_long_or_shorter() {
    let longs = [
        (12, 1_000_000_000),
        (999, 1_000_000_000),
        (1000, 1_000_000_000),
        (54_321, 1_000_000_000),
        (1_000_000, 1_000_000_000),
        (999_999_999, 1_000_000_000),
        (12, 10_000),
        (120, 10_000),
        (12, 10),
        (500, 10),
    ];
    let len = |s: &str| s.chars().count();
    for (long, hz) in longs {
        let tb = Ratio::integer(hz).unwrap();
        let room = widest_wire(long, tb, Ratio::ONE, true);
        let mut n = 2;
        while n <= long {
            let read = did(4, 2, Some(periods([n, n], (1, 1), n)));
            let cells = cells(&wire(), (Some(&read), None), BOTH, tb);
            for (cell, room) in cells.iter().zip(&room) {
                assert!(
                    len(cell.says.english()) <= len(room),
                    "{} in {room}",
                    cell.says.english()
                );
            }
            n = n * 7 + 3;
        }
    }
    let i = analog(|c| c.resolution = Some(Resolution::Step(1e-9)));
    let range = ValueRange {
        lo: -0.0125,
        hi: 0.0999,
    };
    let room = widest_analog(&i, Some(range), true);
    for v in [-0.0125, 0.0999, 0.000_001, -0.000_999_999, 0.0] {
        let read = Read::Values(vec![Some(v), Some(v)]);
        let of = figures(1, [v, v, v, v / 1000.0]);
        let cells = cells(&i, (Some(&read), Some(&of)), BOTH, TB);
        for (cell, room) in cells.iter().zip(&room) {
            assert!(
                len(cell.says.english()) <= len(room),
                "{} in {room}",
                cell.says.english()
            );
        }
    }
    assert_eq!(widest_analog(&i, Some(range), false).len(), 1);
}

fn ends(b: bool) -> Ends {
    let some = |s: &str| b.then(|| s.to_owned());
    Ends {
        a: "1.500\u{a0}µs".into(),
        b: some("2.25\u{a0}ms"),
        length: some("2.2485\u{a0}ms"),
        rate: some("444.7\u{a0}Hz"),
    }
}

fn copied(rows: &[(&ChannelInfo, Vec<Cell>, &str, Option<u64>)], b: bool, falls: bool) -> String {
    let rows: Vec<Row<'_>> = (rows.iter())
        .map(|(channel, cells, note, of)| Row {
            name: &channel.name,
            channel,
            cells,
            note: (*note).to_owned(),
            of: *of,
        })
        .collect();
    copy::table(&ends(b), (&rows, falls), &[])
}

#[test]
fn a_copy_has_its_units_in_its_heads_and_a_block_for_each_unit() {
    let i = analog(|_| {});
    let small = analog(|c| c.name = "I2".into());
    let v = volts();
    let read = |a, b| Read::Values(vec![a, b]);
    let of = |c: &ChannelInfo, read: Read, of| cells(c, (Some(&read), Some(&of)), BOTH, TB);
    let first = of(
        &i,
        read(Some(0.0315), Some(-0.0002)),
        figures(5, [-0.0002, 1.25, 0.03, 4.5e-6]),
    );
    let second = of(&v, read(Some(3.3), None), figures(5, [3.0, 3.5, 3.25, 1.0]));
    let third = of(
        &small,
        read(Some(0.000_001), Some(0.000_001)),
        Err("the block at 12\u{a0}µs is damaged".into()),
    );
    let rows = [
        (&i, first, "", Some(5)),
        (&v, second, "", Some(5)),
        (&small, third, "", None),
    ];
    let expected = "\
A (ms)\tB (ms)\tlength (ms)\trate (Hz)
0.001500\t2.25\t2.2485\t444.7

channel\tat A (A)\tat B (A)\tleast (A)\tgreatest (A)\tmean (A)\tcharge (µC)\tsamples\tnote
I\t0.03150\t-0.0002000\t-0.0002000\t1.250\t0.03000\t4.500\t5\t
I2\t0.000001000\t0.000001000\t\t\t\t\t\tthe block at 12\u{a0}µs is damaged

channel\tat A (V)\tat B (V)\tleast (V)\tgreatest (V)\tmean (V)\tsamples\tnote
V\t3.300\t\t3.000\t3.500\t3.250\t5\t
";
    assert_eq!(copied(&rows, true, false), expected);
}

/// Of values whose unit nobody knows, one shown with a prefix and one without are given in one
/// unit, the minus a plain one.
#[test]
fn a_copy_without_a_unit_gives_all_of_a_column_alike() {
    let x = analog(|c| (c.name, c.unit) = ("x".into(), String::new()));
    let read = Read::Values(vec![Some(-3.3), Some(0.0015)]);
    let of = figures(2, [-3.3, 0.0015, 0.5, 1.0]);
    let cells = cells(&x, (Some(&read), Some(&of)), BOTH, TB);
    let table = copied(&[(&x, cells, "no unit", Some(2))], true, false);
    let last: Vec<&str> = table.lines().skip(3).collect();
    let expected = [
        "channel\tat A\tat B\tleast\tgreatest\tmean\tsamples\tnote",
        "x\t-3.300\t0.001500\t-3.300\t0.001500\t0.5000\t2\tno unit",
    ];
    assert_eq!(last, expected);
}

#[test]
fn a_copy_of_the_wires_has_counts_without_separators_and_words_in_the_note() {
    let stats = periods([1000, 2500], (1499, 1499), 1_499_000);
    let read = did(3000, 1500, Some(stats));
    let mut d = wire();
    d.name = "a\tb".into();
    let moving = cells(&d, (Some(&read), None), (true, true), TB);
    let Read::Between(Some(read)) = did(0, 0, None) else {
        unreachable!()
    };
    let still = Read::Between(Some(Between {
        stays: Some(true),
        ..read
    }));
    let still_wire = wire();
    let still = cells(&still_wire, (Some(&still), None), (true, true), TB);
    let rows = [
        (&d, moving, "2 gaps in span", Some(1499)),
        (&still_wire, still, "", None),
    ];
    let table = copied(&rows, true, true);
    let last: Vec<&str> = table.lines().skip(3).collect();
    let expected = [
        "channel\tedges\tfalls\tshortest (ms)\tmedian (ms)\tlongest (ms)\tclock (Hz)\tperiods\tnote",
        "a b\t3000\t1500\t0.001000\t0.001000\t0.002500\t1000000.0\t1499\t2 gaps in span",
        "A\t\t\t\t\t\t\t\tstays high",
    ];
    assert_eq!(last, expected);
}

#[test]
fn a_copy_at_one_cursor_has_its_time_and_the_pulse_there() {
    let i = analog(|_| {});
    let d = wire();
    let pulse = |level, width: &str, rest: Option<[&str; 4]>| {
        let nth = |n: usize| rest.map(|r| r[n].to_owned());
        Read::Pulse(Some(Box::new(PulseFigures {
            level,
            width: width.into(),
            at_least: rest.is_none(),
            inverse_width: nth(0),
            period: nth(1),
            frequency: nth(2),
            duty: nth(3),
        })))
    };
    let whole = pulse(
        "high",
        "4.00\u{a0}µs",
        Some([
            "250\u{a0}kHz",
            "8.00\u{a0}µs",
            "125\u{a0}kHz",
            "50.0\u{a0}%",
        ]),
    );
    let cut = pulse("low", "1.2\u{a0}ms", None);
    let one = (false, false);
    let value = Read::Values(vec![Some(0.0315)]);
    let of = |c: &ChannelInfo, read: &Read| cells(c, (Some(read), None), one, TB);
    let rows = [
        (&i, of(&i, &value), "", None),
        (&d, of(&d, &whole), "", None),
        (&d, of(&d, &cut), "", None),
        (&d, of(&d, &Read::Pulse(None)), "", None),
    ];
    let expected = "\
A (ms)
0.001500

channel\tat A (mA)\tnote
I\t31.50\t

channel\tlevel\twidth (ms)\t1/width (Hz)\tperiod (ms)\tfrequency (Hz)\tduty (%)\tnote
A\thigh\t0.00400\t250000\t0.00800\t125000\t50.0\t
A\tlow\t1.2\t\t\t\t\tat least
A\t\t\t\t\t\t\tnot recorded here
";
    assert_eq!(copied(&rows, false, false), expected);
}

/// Least and greatest are gone to at the first sample of the stretch that reads as much, as a look
/// at every sample finds it. One that began before the stretch counts from its start.
#[test]
fn the_place_of_an_extreme_is_the_first_that_has_it() {
    let recording = open("energy.tickwave");
    let channels = recording.channels().iter().enumerate();
    let analog: Vec<usize> = channels
        .filter(|(_, c)| !is_wire(c))
        .map(|(c, _)| c)
        .collect();
    for span in [0..960, 47_999..96_001, 48_000..480_000, 959_040..1_200_000] {
        for &c in &analog {
            let at = |t: i64| totals(&recording, c, &(t..t + 1), &GO).ok();
            let samples: Vec<(i64, Totals)> = (span.start..span.end)
                .filter(|t| *t == span.start || t % 960 == 0)
                .filter_map(|t| Some((t, at(t)?)))
                .collect();
            let all = totals(&recording, c, &span, &GO).unwrap();
            for goes in [Goes::Least, Goes::Greatest] {
                let value = all.end(goes).unwrap();
                let first = samples.iter().find(|(_, of)| of.end(goes) == Some(value));
                let found = first_at(&recording, c, (&span, value, goes), &GO).unwrap();
                assert_eq!(found, first.map(|(t, _)| *t), "{c} {goes:?} {span:?}");
                assert!(found.is_some());
            }
            assert_eq!(
                first_at(&recording, c, (&span, -1e9, Goes::Least), &GO).unwrap(),
                None
            );
        }
    }
}
