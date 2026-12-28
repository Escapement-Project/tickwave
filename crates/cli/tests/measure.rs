//! `tickwave measure`: its figures, held to what `look` and the viewers say of the same capture, what it
//! says was left out, and how it ends.

mod common;
#[path = "common/look.rs"]
mod shared;

use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::tickwave;
use escapement_tickwave_view::pairs::{EdgeKind, PairEnd, PairUnit};
use escapement_tickwave_view::{Cache, ChannelKind, Recording};
use serde_json::{Value, json};
use shared::{answer, at, draw, dump, line};

const ENERGY: &str = "../../web/fixtures/energy.tickwave";
const SWD: &str = "../../testdata/decoders/swd-wait-runs.tickwave";
const BURST: &str = "../../web/fixtures/burst.tickwave";

/// The exit status of `tickwave measure` with `args`, its output and its errors.
fn run(args: &[&str]) -> (i32, String, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tickwave"));
    let out = command.arg("measure").args(args).output().unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    (
        out.status.code().unwrap(),
        text(out.stdout),
        text(out.stderr),
    )
}

fn said(args: &[&str]) -> String {
    let (status, out, err) = run(args);
    assert_eq!(status, 0, "{args:?}: {err}");
    out
}

/// The question, the rows and the closing.
struct Whole {
    asked: Value,
    rows: Vec<Value>,
    closing: Value,
}

fn whole(args: &[&str]) -> Whole {
    let out = said(&[args, &["--json"]].concat());
    let mut lines = out.lines().map(|l| serde_json::from_str(l).unwrap());
    let mut question: Value = lines.next().unwrap();
    assert_eq!(question["format"], "tickwave-answer/1");
    assert_eq!(question["command"], "measure");
    let mut rows: Vec<Value> = lines.collect();
    let mut last = rows.pop().unwrap();
    assert_eq!(last["closing"]["rows"], rows.len());
    Whole {
        asked: question["asked"].take(),
        rows,
        closing: last["closing"].take(),
    }
}

/// A row's count, least, median, most and mean.
fn figures(row: &Value) -> Value {
    json!(["count", "least", "median", "most", "mean"].map(|k| row[k].clone()))
}

// ---- The figures ----

#[test]
fn a_clocks_periods_are_rise_to_rise() {
    let dir = tempfile::tempdir().unwrap();
    // It rises at 100, and lasts 40, 40, 100, 40 and 40 from rise to rise.
    let wave = json!([10, 30, 10, 30, 15, 85, 10, 30, 10, 30, 5]);
    let file = draw(&dir, json!({"CLK": {"from": 100, "wave": wave}}));
    let all = whole(&[&file, "CLK"]);
    let end = 1365;
    assert_eq!(
        all.asked,
        json!({"channel": "CLK", "edge": "rise", "after": null, "between": null, "level_of": null, "span": [0, end]})
    );
    let class = |count, long, first| json!({"count": count, "least": long, "most": long, "median": long, "total": count * long, "first": first});
    assert_eq!(
        all.rows,
        [json!({
            "count": 5, "least": 40, "p5": 40, "median": 40, "p95": 100, "most": 100, "mean": 52,
            "mixed": true, "exact": true, "lengths": [class(4, 40, 100), class(1, 100, 180)],
        })]
    );
    let unknown = json!({"count": 0, "ticks": 0, "samples": 0, "first": []});
    assert_eq!(
        all.closing,
        json!({
            "rows": 1, "of": 1, "left_out": {"no_partner": 1, "cut_off": 0}, "two_sources": false,
            "channels": [{"name": "CLK", "edge": "rise", "edges": 6, "known": [0, end], "unknown": unknown}],
        })
    );
    let row = |channel: &str| figures(&whole(&[&file, channel]).rows[0]);
    assert_eq!(row("CLK:rise"), figures(&all.rows[0]));
    assert_eq!(row("CLK:fall"), json!([5, 35, 40, 95, 51]));
    // Of four lengths the median is the second, not one between two that never occurred.
    let part = whole(&[&file, "CLK:fall", "--window", "110..355"]);
    assert_eq!(figures(&part.rows[0]), json!([4, 40, 40, 95, 55]));
    assert_eq!(row("CLK:edge"), json!([11, 5, 15, 85, 265.0 / 11.0]));
}

#[test]
fn a_delay_is_from_the_last_edge_of_the_other_channel() {
    let dir = tempfile::tempdir().unwrap();
    let clock = json!({"from": 100, "wave": [[9, 50, 50]]});
    // Its edges come 12 after a rise, 3 after one, twice after one, and before any.
    let file = draw(
        &dir,
        json!({"CLK": clock, "D": {"from": 40, "wave": [172, 91, 117, 10, 230]}}),
    );
    let all = whole(&[&file, "D", "--after", "CLK:rise"]);
    assert_eq!(
        all.asked["after"],
        json!({"channel": "CLK", "edge": "rise"})
    );
    assert_eq!(all.asked["edge"], "edge");
    assert_eq!(figures(&all.rows[0]), json!([4, 3, 12, 60, 23.75]));
    assert_eq!(all.rows[0]["lengths"][0]["first"], 300);
    // The rise of D at 40 has no rise of CLK before it that is known, and the fall at 430 a rise that
    // another pair ended at.
    let left_out = json!({"no_partner": 1, "not_followed": 5, "cut_off": 2});
    assert_eq!(all.closing["left_out"], left_out);
    let edges = |k: usize| all.closing["channels"][k]["edges"].clone();
    assert_eq!([edges(0), edges(1)], [json!(6), json!(10)]);
    let text = said(&[&file, "D", "--after", "CLK:rise"]);
    for says in [
        "# How long after a rise of CLK each edge of D comes, from 0 ns to 2000 ns",
        "# No one figure stands for these: nine tenths of them last 3 ns to 60 ns",
        "# Left out: 1 edge of D with no rise of CLK since the one before, 5 rises of CLK with no edge \
         of D before the next, 2 edges cut off by a gap or an end",
        "# CLK: 10 rises, no gap recorded",
    ] {
        assert!(line(&text, says).is_some(), "{says}: {text}");
    }
    let falls = whole(&[&file, "D:fall", "--after", "CLK:edge"]);
    assert_eq!(falls.asked["after"]["edge"], "edge");
    assert_eq!(figures(&falls.rows[0]), json!([3, 10, 12, 20, 14]));
}

/// Delays told apart by the level another channel has where each begins: a row for each level, and one for
/// those where it isn't known. One that changes in the same tick as the edge changes after it.
#[test]
fn delays_are_told_apart_by_another_channels_level() {
    let dir = tempfile::tempdir().unwrap();
    // IRQ rises every 1000 from 1000 on. ISR answers after 20, but after 300 or 310 where ERASE is
    // high. ERASE rises with the third IRQ, falls after the fifth, and is lost over the eighth.
    let mut isr = vec![];
    for (k, late) in [20, 20, 20, 300, 310, 20, 20, 20].into_iter().enumerate() {
        let at = 1000 * (k as u64 + 1) + late;
        isr.extend([at, at + 50]);
    }
    let steps: Vec<u64> = isr.windows(2).map(|w| w[1] - w[0]).collect();
    let file = draw(
        &dir,
        json!({
            "IRQ": {"from": 1000, "wave": [[8, 500, 500]]},
            "ISR": {"from": 1020, "wave": steps},
            "ERASE": {"from": 3000, "wave": [2100, 2400, {"lost": [10, 1000, 40]}, 100]},
        }),
    );
    let args = [
        &*file,
        "ISR:rise",
        "--after",
        "IRQ:rise",
        "--level-of",
        "ERASE",
    ];
    let all = whole(&args);
    assert_eq!(all.asked["level_of"], "ERASE");
    let row = |row: &Value| json!([row["level"], figures(row)]);
    assert_eq!(
        all.rows.iter().map(row).collect::<Vec<_>>(),
        [
            json!([false, [5, 20, 20, 20, 20]]),
            json!([true, [2, 300, 300, 310, 305]]),
            json!([null, [1, 20, 20, 20, 20]]),
        ]
    );
    let told = &all.closing["channels"][2];
    assert_eq!(
        (&told["name"], &told["starts"]),
        (&json!("ERASE"), &json!(false))
    );
    let text = said(&args);
    let row = |level: &str| {
        let row = text.lines().find(|l| l.starts_with(level)).unwrap();
        row.split_whitespace().take(3).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(
        ["low", "high", "?"].map(row),
        ["low 5 20", "high 2 300", "? 1 20"]
    );
    assert!(
        line(&text, "# ERASE: low at the start, ").is_some(),
        "{text}"
    );
    // Without it they're one row, as before.
    let one = whole(&args[..4]);
    assert_eq!((one.rows.len(), one.rows[0].get("level")), (1, None));
    assert_eq!(one.asked["level_of"], Value::Null);
    assert_eq!(figures(&one.rows[0]), json!([8, 20, 20, 310, 91.25]));
    // A clock's periods are told apart too, by the level where each begins.
    let periods = whole(&[&file, "IRQ", "--level-of", "ERASE", "--window", "0..7500"]);
    let counts: Vec<&Value> = periods.rows.iter().map(|r| &r["count"]).collect();
    assert_eq!(
        counts,
        [4, 2],
        "none where the level isn't known, and no row for them"
    );
}

/// The level is followed over many reads of the channel, and from a window's start on.
#[test]
fn a_level_is_followed_through_a_long_capture() {
    let dir = tempfile::tempdir().unwrap();
    // The gate changes after every period, 25 before the next begins.
    let file = draw(
        &dir,
        json!({
            "CLK": {"from": 100, "wave": [[20_000, 50, 50]]},
            "GATE": {"from": 75, "wave": [[10_000, 100, 100]]},
        }),
    );
    let counts = |more: &[&str]| -> Vec<Value> {
        let all = whole(&[&[&file, "CLK", "--level-of", "GATE"], more].concat());
        all.rows.iter().map(|r| r["count"].clone()).collect()
    };
    assert_eq!(counts(&[]), [json!(10_000), json!(10_000)]);
    // The first begins at 300, where the gate has been high since 275.
    assert_eq!(counts(&["--window", "250..651"]), [json!(1), json!(2)]);
    // Here at 200, and the gate has been low since before the window.
    assert_eq!(counts(&["--window", "180..451"]), [json!(1), json!(1)]);
}

/// Nothing is measured across lost samples, and how much was left out for them is said.
#[test]
fn what_a_gap_cuts_off_is_counted() {
    let dir = tempfile::tempdir().unwrap();
    let lost = json!({"lost": [10, 300, 40]});
    let clock = json!([[4, 50, 50], lost, 50, [4, 50, 50], lost, 50, 50]);
    let file = draw(&dir, json!({"CLK": {"from": 100, "wave": clock}}));
    let all = whole(&[&file, "CLK"]);
    assert_eq!(all.rows[0]["most"], 100, "none of 400 or so");
    let edges = all.closing["channels"][0]["edges"].as_u64().unwrap();
    let count = all.rows[0]["count"].as_u64().unwrap();
    assert_eq!(edges - count, 3);
    let left_out = json!({"no_partner": 1, "cut_off": 2});
    assert_eq!(all.closing["left_out"], left_out);
    let text = said(&[&file, "CLK"]);
    let says = "# Left out: the first rise, which has none before it, 2 rises after a gap";
    assert!(line(&text, says).is_some(), "{text}");
    assert!(
        line(&text, "rises, not recorded for 600 ns: ").is_some(),
        "{text}"
    );
}

#[test]
fn an_analog_channel_is_timed_from_one_value_to_another() {
    let dir = tempfile::tempdir().unwrap();
    let level = |value: f64, times: u32| json!({"value": value, "times": times});
    let samples = json!([
        level(0.0, 10), level(1.5, 2), level(3.3, 10), level(1.5, 1), level(0.0, 10),
        level(2.47, 4), level(0.0, 10), {"missing": 5}, level(3.3, 10), level(1.0, 3)
    ]);
    let file = draw(&dir, json!({"V": {"samples": samples}}));
    let args = [&*file, "V", "--between", "500mV..2.8V"];
    let all = whole(&args);
    assert_eq!(
        all.asked["between"],
        json!({"low": 0.5, "high": 2.8, "unit": "V"})
    );
    assert_eq!(all.asked["edge"], json!(null));
    let row = |k: usize| (all.rows[k]["goes"].as_str().unwrap(), figures(&all.rows[k]));
    let none = json!([0, null, null, null, null]);
    assert_eq!(row(0), ("rise", json!([1, 3, 3, 3, 3])));
    assert_eq!(row(1), ("fall", json!([1, 2, 2, 2, 2])));
    assert_eq!(row(2), ("low_and_back", json!([1, 5, 5, 5, 5])));
    assert_eq!(row(3), ("high_and_back", none));
    assert_eq!(all.rows[2]["farthest"], json!({"value": 2.47, "tick": 33}));
    let left_out = json!({"no_partner": 1, "cut_off": 1});
    assert_eq!(all.closing["left_out"], left_out);
    let channel = &all.closing["channels"][0];
    let has = ["samples", "every", "least", "most"].map(|k| channel[k].clone());
    assert_eq!(json!(has), json!([60, 1, 0.0, 3.3]));

    let text = said(&args);
    let lines: Vec<&str> = text.lines().skip(1).collect();
    assert_eq!(
        lines,
        [
            "# How long V takes from 500 mV to 2.8 V, and back, from 0 ns to 1065 ns",
            "# goes          count  least  nine tenths  median  most  mean",
            "low to high         1  3 ns   3 ns         3 ns    3 ns  3 ns",
            "high to low         1  2 ns   2 ns         2 ns    2 ns  2 ns",
            "low, and back       1  5 ns   5 ns         5 ns    5 ns  5 ns",
            "high, and back      0  -      -            -       -     -",
            "# low, and back: got as far as 2.47 V, at tick 33, 33 ns",
            "# Left out: 1 under way at the start or the end, 1 with a gap on the way",
            "# V: 60 samples from 0 V to 3.3 V, one every 1 ns, not recorded for 1.007 us: 46 ns to 52 \
             ns, 64 ns to 1065 ns",
        ]
    );
}

/// Sampled once in 960 ticks, two rises alike come one sample apart, and that isn't mixed.
#[test]
fn the_step_is_the_channels_own() {
    let all = whole(&[ENERGY, "V", "--between", "3.286V..3.29V"]);
    assert_eq!(all.closing["channels"][0]["every"], 960);
    let row = |row: &Value| json!(["p5", "p95", "mixed"].map(|k| row[k].clone()));
    assert_eq!(row(&all.rows[0]), json!([960, 1920, false]));
    assert_eq!(row(&all.rows[1]), json!([960, 1920, false]));
    let more = whole(&[ENERGY, "V", "--between", "3.29V..3.295V"]);
    assert_eq!(row(&more.rows[1]), json!([960, 2880, true]));
}

/// A source with ticks of its own: how long something lasts is exact where the place is rounded.
#[test]
fn a_length_is_its_sources_ticks() {
    let dir = tempfile::tempdir().unwrap();
    let file = draw(
        &dir,
        json!({
            "slow": {"from": 100, "wave": [50]},
            "fast": {"from": 301, "wave": [[10, 3, 4]], "ticks": 2}
        }),
    );
    let fast = whole(&[&file, "fast"]);
    assert_eq!(figures(&fast.rows[0]), json!([10, 3.5, 3.5, 3.5, 3.5]));
    assert_eq!(fast.closing["two_sources"], false);
    // Between the two it's the recording's ticks, each as good as the merge.
    let both = whole(&[&file, "fast", "--after", "slow:fall"]);
    assert_eq!(both.rows[0]["least"], 0);
    assert_eq!(both.closing["two_sources"], true);
    let text = said(&[&file, "fast", "--after", "slow:fall"]);
    let says =
        "# fast and slow were recorded by two instruments: a time between them is only as good";
    assert!(line(&text, says).is_some(), "{text}");
}

/// Each instrument's edge is off by up to a tick of its own, so between two of them delays of one size
/// lie as far apart as both.
#[test]
fn two_instruments_steps_add_up() {
    let dir = tempfile::tempdir().unwrap();
    let file = draw(
        &dir,
        json!({
            "A": {"from": 100, "wave": [[10, 50, 50]]},
            "B": {"from": 208, "wave": [[5, 204, 196]], "ticks": 2},
            "C": {"from": 208, "wave": [[5, 206, 194]], "ticks": 2}
        }),
    );
    let row = |channel: &str| {
        let all = whole(&[&file, channel, "--after", "A:rise"]);
        json!(["least", "most", "mixed"].map(|k| all.rows[0][k].clone()))
    };
    // With a tick of A's and half a one, two ticks apart may be one delay, and three are two.
    assert_eq!(row("B"), json!([4, 6, false]));
    assert_eq!(row("C"), json!([4, 7, true]));
}

#[test]
fn a_second_a_tick_and_a_femtosecond_a_tick_are_told_alike() {
    let dir = tempfile::tempdir().unwrap();
    for (unit, period) in [("1s", "3 s"), ("1fs", "0.003 ps")] {
        let file = at(&dir, "scaled.vcd");
        let dump = common::vcd(&[("A", false, vec![1, 3, 4, 5, 7])], 9);
        std::fs::write(&file, dump.replace("1ns", unit)).unwrap();
        let row = &whole(&[&file, "top.A"]).rows[0];
        assert_eq!(figures(row), json!([2, 3, 3, 3, 3]));
        let text = said(&[&file, "top.A"]);
        let row = text.lines().nth(3).unwrap().split("  ").map(str::trim);
        let row: Vec<&str> = row.filter(|cell| !cell.is_empty()).collect();
        assert_eq!(row, ["2", period, period, period, period, period]);
    }
}

/// Past 2^53 a place is no float's, and a length is still the one there.
#[test]
fn places_past_what_a_float_holds_are_exact() {
    let dir = tempfile::tempdir().unwrap();
    let file = at(&dir, "far.vcd");
    let from = (1u64 << 53) - 1000;
    let edges = vec![from + 1, from + 2, from + 5, from + 6, from + 9];
    let dump = common::vcd(&[("A", false, edges)], (1 << 53) - 1);
    std::fs::write(&file, dump).unwrap();
    let row = &whole(&[&file, "top.A"]).rows[0];
    assert_eq!(figures(row), json!([2, 4, 4, 4, 4]));
    assert_eq!(row["lengths"][0]["first"], from + 1);
}

#[test]
fn nothing_to_measure_is_an_answer() {
    let dir = tempfile::tempdir().unwrap();
    let file = draw(
        &dir,
        json!({"A": {"from": 100, "wave": [50, 50]}, "N": {"wave": null, "samples": [], "ends": 0}}),
    );
    for (args, left_out) in [
        (
            &["A", "--window", "500..600"][..],
            json!({"no_partner": 0, "cut_off": 0}),
        ),
        (
            &["A", "--at", "100"],
            json!({"no_partner": 1, "cut_off": 0}),
        ),
        (&["N"], json!({"no_partner": 0, "cut_off": 0})),
        (
            &["A:fall", "--after", "N:rise"],
            json!({"no_partner": 0, "not_followed": 0, "cut_off": 1}),
        ),
    ] {
        let args = [&[&*file], args].concat();
        let none = whole(&args);
        assert_eq!(none.closing["left_out"], left_out, "{args:?}");
        let row = json!({"count": 0, "least": null, "p5": null, "median": null, "p95": null,
            "most": null, "mean": null, "mixed": false, "exact": true, "lengths": []});
        assert_eq!(none.rows, [row], "{args:?}");
        let text = said(&args);
        let says = "      0  -      -            -       -     -";
        assert!(line(&text, says).is_some(), "{text}");
        let nothing = left_out["no_partner"] == 0 && left_out["cut_off"] == 0;
        assert_eq!(
            line(&text, "# Nothing was left out").is_some(),
            nothing,
            "{text}"
        );
    }
    let never = whole(&[&file, "N"]).closing;
    assert_eq!(never["channels"][0]["known"], json!(null));
    let past = whole(&[&file, "A", "--window", "100..9999999"]).asked;
    assert_eq!(
        (&past["span"], &past["window"]),
        (&json!([100, 1200]), &json!([100, 9_999_999]))
    );
    let text = said(&[&file, "A", "--window", "100..9999999"]);
    let says = "from 100 ns to 1200 ns, which is all the recording has of the window";
    assert!(line(&text, says).is_some(), "{text}");
}

/// Past 65,536 lengths that differ, the figures are near and say so.
#[test]
fn figures_that_are_near_say_so() {
    let dir = tempfile::tempdir().unwrap();
    // From 200 ns up, each a tick longer than the one before.
    let edges = (0..70_000u64).flat_map(|k| {
        let rise = 1000 + 200 * k + k * k.saturating_sub(1) / 2;
        [rise, rise + 50]
    });
    let file = dump(&dir, &[("A", false, edges.collect())]);
    let row = &whole(&[&file, "top.A"]).rows[0];
    let ends = ["count", "least", "most", "exact"].map(|k| row[k].clone());
    assert_eq!(json!(ends), json!([69_999, 200, 70_198, false]));
    let median = row["median"].as_f64().unwrap();
    assert!((median / 35_199.0 - 1.0).abs() < 1.0 / 64.0, "{median}");
    let text = said(&[&file, "top.A"]);
    let says = "# More than 65,536 lengths of these differ: the median and the nine tenths are within 1/64";
    assert!(line(&text, says).is_some(), "{text}");
}

// ---- What it's held to ----

/// `look` and `measure` give one figure for one thing: how long a channel is high, low and either.
#[test]
fn lengths_are_what_look_says_they_are() {
    let fixture = |name: &str| format!("../../web/fixtures/{name}.tickwave");
    for (file, channel) in [
        (SWD, "SWCLK"),
        (SWD, "SWDIO"),
        (&fixture("identify-swd"), "SWDIO"),
        (&fixture("identify-jtag"), "TCK"),
        (&fixture("paged-gaps"), "A"),
        (&fixture("middle-gap"), "A"),
        (ENERGY, "DIO0"),
    ] {
        let look = answer(&[file, channel]);
        let lengths = &look["channels"][0]["lengths"];
        let to = |which: &str| format!("{channel}:{which}");
        let high = whole(&[file, &to("fall"), "--after", &to("rise")]);
        let low = whole(&[file, &to("rise"), "--after", &to("fall")]);
        let all = whole(&[file, &to("edge")]);
        assert_eq!(high.rows[0]["lengths"], lengths["high"], "{file}");
        assert_eq!(low.rows[0]["lengths"], lengths["low"], "{file}");
        assert_eq!(all.rows[0]["lengths"], lengths["all"], "{file}");
        let known = ["known", "unknown"];
        let (look, told) = (&look["channels"][0], &all.closing["channels"][0]);
        assert_eq!(known.map(|k| &look[k]), known.map(|k| &told[k]), "{file}");
    }
}

/// The viewers' "Edge to edge" and their reading of a clock, over whole recordings and parts of them.
#[test]
fn figures_are_what_the_viewers_say_they_are() {
    use EdgeKind::{Edge, Fall, Rise};

    let never = AtomicBool::new(false);
    let dir = tempfile::tempdir().unwrap();
    // Two instruments, the second's clock a little slower.
    let both = at(&dir, "both.tickwave");
    let merge = [
        "merge",
        SWD,
        SWD,
        "--stretch",
        "2=100ppm",
        "--align",
        "2=3",
        "-o",
        &both,
    ];
    let (ok, _, err) = tickwave(&merge);
    assert!(ok, "{err}");
    // One whose data line was moved.
    let (dump, moved) = (at(&dir, "one.vcd"), at(&dir, "moved.tickwave"));
    for args in [
        &["export", SWD, "-o", &dump][..],
        &[
            "convert",
            "vcd",
            &dump,
            "--offset",
            "SWDIO=37ns",
            "-o",
            &moved,
        ],
    ] {
        let (ok, _, err) = tickwave(args);
        assert!(ok, "{err}");
    }
    let (mut pairs, mut between_two) = (0, 0);
    for file in [
        SWD,
        "../../web/fixtures/identify-swd.tickwave",
        "../../web/fixtures/paged-gaps.tickwave",
        ENERGY,
        &both,
        &moved,
    ] {
        let bytes = std::fs::read(file).unwrap();
        let rec = Recording::open(Arc::new(bytes), Cache::new(16 << 20)).unwrap();
        let mut digital = rec.channels().iter();
        let mut next = || digital.find(|c| c.kind == ChannelKind::Digital);
        let a = &next().unwrap().name;
        let b = &std::iter::from_fn(next).last().map_or(a, |c| &c.name);
        let index = |name: &str| rec.channel(name).unwrap();
        let length = rec.length();
        for (from, to) in [(0, length), (length / 3, length / 2)] {
            let window = format!("{from}..{to}");
            for (first, second) in [(Rise, Edge), (Fall, Rise), (Edge, Fall)] {
                let ends = [(a, first), (b, second)].map(|(name, kind)| PairEnd {
                    channel: index(name),
                    kind,
                });
                let want = rec.pairs(ends, from..to, &never).unwrap();
                let args = [
                    file,
                    &format!("{b}:{}", second.word()),
                    "--after",
                    &format!("{a}:{}", first.word()),
                    "--window",
                    &window,
                ];
                let got = whole(&args);
                let m = match want.unit {
                    PairUnit::Source(m) => m.num() as f64 / m.den() as f64,
                    PairUnit::Axis(_) => 1.0,
                };
                let long = |t: Option<i64>| t.map(|t| t as f64 * m);
                let row = &got.rows[0];
                assert_eq!(row["count"], want.count, "{args:?}");
                assert_eq!(row["median"].as_f64(), long(want.median), "{args:?}");
                let ticks = |p: &escapement_tickwave_view::pairs::Pair| p.ticks;
                let ends = [&want.shortest, &want.longest].map(|l| long(l.first().map(ticks)));
                assert_eq!(
                    [row["least"].as_f64(), row["most"].as_f64()],
                    ends,
                    "{args:?}"
                );
                let left_out = json!({"no_partner": want.alone[1].count,
                    "not_followed": want.alone[0].count, "cut_off": want.unsure.count});
                assert_eq!(got.closing["left_out"], left_out, "{args:?}");
                assert_eq!(
                    got.closing["two_sources"],
                    matches!(want.unit, PairUnit::Axis(_))
                );
                match want.unit {
                    PairUnit::Source(_) => pairs += want.count,
                    PairUnit::Axis(_) => between_two += want.count,
                }
            }
            let want = rec.periods(index(a), from..to, &never).unwrap().stats;
            let got = whole(&[file, a, "--window", &window]);
            let m = rec.mapping(index(a)).unwrap().m();
            let long = |t: i64| t as f64 * m.num() as f64 / m.den() as f64;
            let row = &got.rows[0];
            assert_eq!(row["count"], want.as_ref().map_or(0, |w| w.count), "{file}");
            if let Some(w) = want {
                let want = [Some(w.source_min), w.source_median, Some(w.source_max)];
                let got = ["least", "median", "most"].map(|k| row[k].as_f64());
                assert_eq!(got, want.map(|t| t.map(long)), "{file}");
            }
        }
    }
    assert!(
        pairs > 4_000 && between_two > 500,
        "{pairs} and {between_two}"
    );
}

/// 4 million edges, which would take 32 MB if they were held.
#[cfg(target_os = "linux")]
#[test]
fn a_long_capture_is_measured_in_64_mib() {
    let window = "1800000000001..1800008000001";
    let all = whole(&[BURST, "D", "--window", window]);
    assert_eq!(all.closing["channels"][0]["edges"], 2_000_000);
    let peak = shared::peak_of("measure", &[BURST, "D", "--window", window]);
    assert!(peak < 64, "{peak} MiB");
}

// ---- The text ----

#[test]
fn the_text_says_what_no_one_figure_stands_for() {
    let dir = tempfile::tempdir().unwrap();
    // 30 periods of 40 ns and then 20 of 100 ns.
    let slow = (0..=40).map(|k| 1200 + k * 50);
    let edges = (0..60).map(|k| k * 20).chain(slow).map(|t| t + 10_000);
    let file = dump(&dir, &[("CLK", false, edges.collect())]);
    let text = said(&[&file, "top.CLK"]);
    let lines: Vec<&str> = text.lines().collect();
    let head = "# drawn.vcd: 1013.2 us, ticks of 1 ns, blake3:";
    assert!(lines[0].starts_with(head), "{text}");
    assert_eq!(
        lines[1..],
        [
            "# Periods of top.CLK, rise to rise, from 0 us to 1013.2 us",
            "# count  least  nine tenths      median  most    mean",
            "     50  40 ns  40 ns to 100 ns  40 ns   100 ns  64 ns",
            "# No one figure stands for these: nine tenths of them last 40 ns to 100 ns",
            "# count  length  first tick       time",
            "     30  40 ns        10000  10.000 us",
            "     20  100 ns       11200  11.200 us",
            "# Left out: the first rise, which has none before it",
            "# top.CLK: 51 rises, no gap recorded",
        ]
    );
    // One of one speed says nothing of the kind, and its one length needs no list.
    let steady = said(&[&file, "top.CLK", "--window", "10us..11.2us"]);
    assert!(!steady.contains("No one figure"), "{steady}");
    assert!(!steady.contains("first tick"), "{steady}");
    assert_eq!(steady.lines().count(), 6, "{steady}");
}

/// A line that isn't a row starts with a #, however wide the rows are.
#[test]
fn only_rows_start_without_a_mark() {
    let window = "1800000000001..1800008000001";
    let text = said(&[BURST, "D", "--window", window]);
    let row = text.lines().find(|l| !l.starts_with('#')).unwrap();
    assert!(row.starts_with("1,999,999  "), "{text}");
    let heads = text.lines().filter(|l| l.starts_with("#   count  "));
    assert_eq!(heads.count(), 1, "{text}");
    assert_eq!(text.lines().filter(|l| !l.starts_with('#')).count(), 1);
}

/// Lengths that are spread out and in no groups: where they come is said all the same.
#[test]
fn lengths_in_one_group_are_listed_where_they_are_mixed() {
    let dir = tempfile::tempdir().unwrap();
    let wave: Vec<i64> = (0..120).flat_map(|k| [10, 20 + k]).collect();
    let file = draw(&dir, json!({"A": {"from": 10, "wave": wave}}));
    let text = said(&[&file, "A"]);
    for says in [
        "# No one figure stands for these: nine tenths of them last 36 ns to 143 ns",
        "    120  30 ns to 149 ns          10  0.010 us",
    ] {
        assert!(line(&text, says).is_some(), "{says}: {text}");
    }
}

/// The mean of a clock's periods is finer than a tick, as their sum is right to one. That of delays isn't.
#[test]
fn a_mean_has_the_digits_its_lengths_carry() {
    let dir = tempfile::tempdir().unwrap();
    // A clock of 4.17 ns, sampled each ns.
    let edges: Vec<u64> = (0..2000).map(|k| 1000 + k * 417 / 200).collect();
    let file = dump(&dir, &[("CLK", false, edges)]);
    let text = said(&[&file, "top.CLK"]);
    let says = "    999  4 ns   4 ns to 5 ns  4 ns    5 ns  4.169 ns";
    assert!(line(&text, says).is_some(), "{text}");
    assert!(!text.contains("No one figure"), "{text}");
    let mean = |args: &[&str]| {
        let text = said(args);
        let row = text.lines().nth(3).unwrap().rsplit_once("  ").unwrap();
        row.1.to_owned()
    };
    let highs = mean(&[&file, "top.CLK:fall", "--after", "top.CLK:rise"]);
    assert_eq!(highs, "2 ns");
    // Each gap ends a run whose own ends are off by a tick, so with 30 of them the mean is coarser.
    let run = json!([[10, 2, 2, 2, 2, 2, 3], {"lost": [2, 20, 2]}, 2]);
    let run = run.as_array().unwrap();
    let repeated = |n: usize| [&[json!(n)][..], run].concat();
    let gaps = draw(&dir, json!({"CLK": {"from": 10, "wave": [repeated(30)]}}));
    assert_eq!(mean(&[&gaps, "CLK"]), "4.3 ns");
}

#[test]
fn a_long_list_keeps_the_ends_and_the_commonest() {
    let dir = tempfile::tempdir().unwrap();
    // 60 lengths, each a tenth longer than the one before, those in the middle twice.
    let mut wave = Vec::new();
    let mut long = 100.0f64;
    for k in 0..60 {
        for _ in 0..=usize::from((10..45).contains(&k)) {
            wave.extend([50, long as i64 - 50]);
        }
        long *= 1.1;
    }
    wave.push(50);
    let file = draw(&dir, json!({"A": {"from": 10, "wave": wave}}));
    let all = whole(&[&file, "A"]);
    let lengths = all.rows[0]["lengths"].as_array().unwrap();
    assert_eq!(lengths.len(), 60);
    let text = said(&[&file, "A"]);
    let says = "# 40 of 60 lengths: the shortest, the longest, and the commonest of the rest. --json has \
                them all";
    assert!(line(&text, says).is_some(), "{text}");
    let listed: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .skip(1)
        .collect();
    assert_eq!(listed.len(), 40);
    let firsts = |lengths: &[&Value]| {
        lengths.iter().all(|l| {
            let first = format!("  {}  ", l["first"]);
            listed.iter().any(|line| line.contains(&first))
        })
    };
    let twice: Vec<&Value> = lengths.iter().filter(|l| l["count"] == 2).collect();
    assert_eq!(twice.len(), 35);
    assert!(
        firsts(&twice) && firsts(&[&lengths[0], &lengths[59]]),
        "{text}"
    );
}

/// A name can't act on the terminal it's shown on.
#[test]
fn a_name_does_nothing_to_a_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let name = "D\u{1b}[2J\u{202e}\n";
    let file = draw(
        &dir,
        json!({name: {"from": 10, "wave": [20, 20]}, "A": {"from": 5, "wave": [20]}}),
    );
    let after = format!("{name}:rise");
    for args in [
        vec![&*file, name],
        vec![&*file, name, "--json"],
        vec![&*file, "A", "--after", &after],
    ] {
        let text = said(&args);
        assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text:?}");
        assert!(text.contains("D\\u"), "{text:?}");
    }
    for args in [
        &[&*file, "NO"][..],
        &[&file, name, "--between", "1V..2V"],
        &[&file, "A", "--after", name],
    ] {
        let (status, _, err) = run(args);
        assert_ne!(status, 0);
        assert!(!err.contains(['\u{1b}', '\u{202e}']), "{err:?}");
    }
}

// ---- What it refuses, and how it ends ----

#[test]
fn a_name_that_reads_two_ways_is_refused_with_both() {
    let dir = tempfile::tempdir().unwrap();
    let wave = json!({"from": 10, "wave": [20, 20]});
    let volts = json!({"samples": [{"value": 0, "times": 5}, {"value": 3, "times": 5}]});
    let file = draw(
        &dir,
        json!({"A": wave, "A:rise": wave, "-D": wave, "C:": wave, "V:fall": volts}),
    );
    for (args, instead) in [
        (&["A:rise"][..], "\"A:rise:rise\""),
        (&["A", "--after", "A:rise"], "\"A:rise:edge\""),
        (&["A:rise", "--after", "A:fall"], "\"A:rise:edge\""),
    ] {
        let (status, out, err) = run(&[&[&*file], args].concat());
        assert_eq!((status, &*out), (2, ""), "{err}");
        for reading in ["the channel of that name", "a channel \"A\"", instead] {
            assert!(err.contains(reading), "{args:?}: {err}");
        }
    }
    let named = |args: &[&str]| whole(&[&[&*file], args].concat()).asked;
    assert_eq!(named(&["A:rise:rise"])["channel"], "A:rise");
    assert_eq!(named(&["A:rise:fall"])["edge"], "fall");
    assert_eq!(named(&["C:"])["channel"], "C:");
    let after = json!({"channel": "A:rise", "edge": "edge"});
    assert_eq!(named(&["C:", "--after", "A:rise:edge"])["after"], after);
    // --between has all ways, so there the name is whole.
    let volts = named(&["V:fall", "--between", "1V..2V"]);
    assert_eq!(volts["channel"], "V:fall");
    // One that begins as an option does.
    let out = said(&["--json", "--after", "-D:rise", "--", &file, "-D"]);
    assert!(out.contains("\"channel\":\"-D\""), "{out}");
}

#[test]
fn what_is_not_there_exits_with_5_and_what_cannot_be_told_with_6() {
    let unavailable = "../../web/fixtures/unavailable.tickwave";
    let volts = ["--between", "1V..2V"];
    for (args, status, says) in [
        (
            &[SWD, "swclk"][..],
            5,
            "no channel \"swclk\"; the recording has [\"SWCLK\", \"SWDIO\"]\n",
        ),
        (&[SWD, "SWCLK:up"], 5, "no channel \"SWCLK:up\";"),
        (&[SWD, "SWCLK", "--after", "D:rise"], 5, "no channel \"D\";"),
        (&[SWD, "SWCLK", "--after", "D"], 5, "no channel \"D\";"),
        (&[ENERGY, "v", volts[0], volts[1]], 5, "no channel \"v\";"),
        (
            &[ENERGY, "V:rise", volts[0], volts[1]],
            5,
            "no channel \"V:rise\";",
        ),
        (&[ENERGY, "V"], 6, "channel \"V\" is analog"),
        (
            &[ENERGY, "DIO0", "--after", "V:rise"],
            6,
            "channel \"V\" is analog",
        ),
        (
            &[ENERGY, "P"],
            6,
            "worked out from I and V, and has no edges",
        ),
        (
            &[ENERGY, "P", volts[0], volts[1]],
            6,
            "worked out from I and V, and has no samples of its own",
        ),
        (
            &[ENERGY, "DIO0", volts[0], volts[1]],
            6,
            "channel \"DIO0\" is digital: it has edges, and no values for --between",
        ),
        (
            &[unavailable, "V"],
            6,
            "channel V is unavailable to this reader",
        ),
        (
            &[unavailable, "V", volts[0], volts[1]],
            6,
            "channel V is unavailable to this reader",
        ),
        (
            &[SWD, "SWDIO", "--after", "SWCLK"],
            2,
            "\"SWCLK:rise\", \"SWCLK:fall\" or \"SWCLK:edge\"",
        ),
        (
            &[ENERGY, "V", "--between", "1..2"],
            2,
            "its values are in V: give both of --between with that unit, as 0.5V..2.8V",
        ),
        (
            &[ENERGY, "V", "--between", "1A..2A"],
            2,
            "its values are in V",
        ),
        (&[ENERGY, "V", "--between", "2V..1V"], 2, "has to be below"),
        (&[ENERGY, "V", "--between", "2V"], 2, "expected LOW..HIGH"),
        (
            &[ENERGY, "V", "--after", "DIO0:rise", volts[0], volts[1]],
            2,
            "cannot be used with",
        ),
        (&[SWD, "SWCLK", "--level-of", "D"], 5, "no channel \"D\";"),
        (
            &[ENERGY, "DIO0", "--level-of", "V"],
            6,
            "channel \"V\" is analog: --level-of tells them apart by a digital channel's level",
        ),
        (
            &[ENERGY, "V", "--level-of", "DIO0", volts[0], volts[1]],
            2,
            "cannot be used with",
        ),
        (&[SWD], 2, "<CHANNEL"),
        (&["no-such-file.tickwave", "A"], 1, "no-such-file.tickwave"),
    ] {
        let (code, out, err) = run(args);
        assert_eq!((code, &*out), (status, ""), "{args:?}: {err}");
        assert!(err.contains(says), "{args:?}: {err}");
    }
    // The command it gives for an analog channel runs.
    let (_, _, err) = run(&[ENERGY, "V"]);
    let command = err.trim_end().split_once("tickwave look ").unwrap().1;
    let args: Vec<&str> = command.split(' ').collect();
    assert!(tickwave(&[&["look"], &args[..]].concat()).0, "{command}");
}

/// Only a whole answer has a closing, and what can't be read whole gets no answer.
#[test]
fn an_answer_that_fails_has_no_closing() {
    let dir = tempfile::tempdir().unwrap();
    // A recording whose second half is damaged.
    let mut bytes = std::fs::read("../../web/fixtures/identify-swd.4k.tickwave").unwrap();
    bytes[3000..3064].fill(0xA5);
    let broken = at(&dir, "broken.tickwave");
    std::fs::write(&broken, bytes).unwrap();
    for json in [&[][..], &["--json"]] {
        let args = [&[&*broken, "SWCLK"], json].concat();
        let (status, out, err) = run(&args);
        assert_eq!((status, &*out), (1, ""), "{err}");
        assert!(
            err.contains("reading ") && err.contains("broken.tickwave"),
            "{err}"
        );
    }
    #[cfg(target_os = "linux")]
    {
        let full = std::fs::File::options()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .args(["measure", SWD, "SWCLK", "--json"])
            .stdout(full)
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{err}");
        assert!(err.contains("writing the answer"), "{err}");
    }
}
