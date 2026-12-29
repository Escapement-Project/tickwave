//! `tickwave look FILE --against OTHER`: what it says differs, and what it leaves for what it is.

mod common;
#[path = "common/look.rs"]
mod shared;

use std::path::Path;

use common::{tickwave, uart, vcd};
use serde_json::{Value, json};
use shared::{answer, at, drawn, i2c, i2c_joined, line, said};
use tempfile::TempDir;

/// Numbers in no order, the same each run and unlike for each seed.
struct Any(u64);

impl Any {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let x = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        (x ^ (x >> 27)) % n
    }
}

/// A board that powers up, lets its processor go, and then polls a sensor and writes a log.
struct Board {
    /// When it's switched on, when the recording begins, and how long that is, in ns.
    on: u64,
    begins: u64,
    length: u64,
    /// How often it's sampled.
    tick: u64,
    /// How long after power is good the reset is let go.
    hold: u64,
    polls: usize,
    /// Whether the sensor answers.
    answers: bool,
    /// How much faster its I2C clock is, in parts of a thousand.
    faster: i64,
    /// By how many parts of a thousand each of its times varies.
    jitter: u64,
    seed: u64,
}

const HEALTHY: Board = Board {
    on: 5_000_000,
    begins: 0,
    length: 200_000_000,
    tick: 1,
    hold: 2_100_000,
    polls: 40,
    answers: true,
    faster: 0,
    jitter: 0,
    seed: 0,
};

impl Board {
    fn record(&self, dir: &TempDir, name: &str) -> String {
        let mut any = Any(self.seed);
        let mut about = |ns: u64| {
            let by = ns * self.jitter / 1000;
            ns - by + any.below(2 * by + 1)
        };
        let good = self.on + about(1_900_000);
        let reset = good + about(self.hold);
        let mut wires = [Vec::new(), Vec::new()];
        let mut t = reset + about(800_000);
        for _ in 0..self.polls {
            let data = [about(1 << 20), about(1 << 21)].map(|n| (n % 251) as u8);
            let read = [(0x91, true), (data[0], true), (data[1], false)];
            let message = if self.answers {
                &read[..]
            } else {
                &[(0x91, false)]
            };
            for (wire, line) in wires.iter_mut().zip(i2c(&[message])) {
                let scaled = |e: &u64| (e - 1_000_000) as i64 * (1000 - self.faster) / 1000;
                wire.extend(line.edges.iter().map(|e| t + scaled(e) as u64));
            }
            t += about(4_000_000);
        }
        let mut log = Vec::new();
        let mut t = reset + about(3_000_000);
        let end = self.begins + self.length;
        while t < end {
            let text = format!("T={}.{} ok\r\n", 20 + about(4000) % 9, about(7000) % 10);
            log.extend(uart(text.as_bytes(), t, 8681));
            t += about(20_000_000);
        }
        let blinks = (0..20).map(|k| reset + 1_000_000 + 25_000_000 * k);
        let [scl, sda] = wires;
        let channels = [
            ("VDD", false, vec![self.on]),
            ("PG", false, vec![good]),
            ("nRST", false, vec![reset]),
            ("SCL", true, scl),
            ("SDA", true, sda),
            ("LOG", true, log),
            ("LED", false, blinks.collect()),
        ];
        let channels = channels.map(|(name, starts, mut edges)| {
            let before = edges.iter().filter(|&&t| t < self.begins).count();
            edges.retain(|&t| (self.begins..end).contains(&t));
            let sampled = |t: u64| (t - self.begins).div_ceil(self.tick) * self.tick;
            edges.iter_mut().for_each(|t| *t = sampled(*t));
            (name, starts != (before % 2 == 1), edges)
        });
        let path = at(dir, name);
        std::fs::write(&path, vcd(&channels, self.length)).unwrap();
        path
    }
}

/// What it says of two recordings of `channels`, as testdata/look/README.md describes them.
fn told(one: Value, two: Value) -> String {
    told_with(one, two, &[])
}

fn told_with(one: Value, two: Value, args: &[&str]) -> String {
    let dir = tempfile::tempdir().unwrap();
    let files = [("one", one), ("two", two)].map(|(name, channels)| {
        let path = at(&dir, &format!("{name}.tickwave"));
        std::fs::write(&path, drawn::recording(&json!({ "channels": channels }))).unwrap();
        path
    });
    said(&[&[files[0].as_str(), "--against", &files[1]], args].concat())
}

/// A channel of a VCD file: its name, its level at the start, and when it changes, in ns.
type Line<'a> = (&'a str, bool, Vec<u64>);

/// What it says of two VCD files, each its channels and when it ends.
fn dumped(one: (&[Line], u64), two: (&[Line], u64), args: &[&str]) -> String {
    let dir = tempfile::tempdir().unwrap();
    let files = [("one", one), ("two", two)].map(|(name, (channels, end))| {
        let path = at(&dir, &format!("{name}.vcd"));
        std::fs::write(&path, vcd(channels, end)).unwrap();
        path
    });
    said(&[&[files[0].as_str(), "--against", &files[1]], args].concat())
}

/// The lines under a title, or none.
fn under<'a>(text: &'a str, title: &str) -> Vec<&'a str> {
    let mut lines = text.lines().skip_while(|l| *l != title).skip(1);
    lines
        .by_ref()
        .take_while(|l| !l.is_empty())
        .map(str::trim)
        .collect()
}

/// What it says differs, a line each.
fn differ(text: &str) -> Vec<&str> {
    let differ = under(text, "What differs");
    let nothing = line(text, "Nothing differs").is_some();
    assert_eq!(differ.is_empty(), nothing, "{text}");
    differ
}

// ---- Boards ----

/// Two runs of one board: other data on its lines, a poll more, another moment of starting, and times that
/// vary by up to 2 %. In some, the recordings begin in the middle of its traffic, or see a time to 42 ns.
#[test]
fn two_runs_of_a_healthy_board_do_not_differ() {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for seed in 0..45 {
        let late = seed / 15 == 1;
        let one = Board {
            begins: if late { 30_000_000 } else { 0 },
            tick: if seed / 15 == 2 { 42 } else { 1 },
            jitter: [0, 1, 5, 10, 20][seed as usize % 5],
            polls: if late { 80 } else { 40 },
            seed,
            ..HEALTHY
        };
        let two = Board {
            on: one.on + 1_234_567 * (seed % 7),
            begins: if late {
                one.begins + 7_654_321 * (seed % 4)
            } else {
                0
            },
            polls: one.polls + seed as usize % 3,
            seed: seed + 1000,
            ..one
        };
        let files = [one.record(&dir, "one.vcd"), two.record(&dir, "two.vcd")];
        let text = said(&[&files[0], "--against", &files[1]]);
        if !differ(&text).is_empty() || late != line(&text, "aren't lined up").is_some() {
            wrong.push(format!("seed {seed}: {text}"));
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

/// The board whose reset is let go too soon, whose sensor doesn't answer then, and whose clock is a little
/// slower. testdata/look/answers/against.txt has all of what it says.
#[test]
fn a_board_that_fails_is_held_to_one_that_works() {
    let dir = tempfile::tempdir().unwrap();
    let good = Board {
        jitter: 10,
        ..HEALTHY
    }
    .record(&dir, "good.vcd");
    let bad = Board {
        on: 8_200_000,
        hold: 120_000,
        polls: 3,
        answers: false,
        faster: -13,
        jitter: 10,
        seed: 1,
        ..HEALTHY
    }
    .record(&dir, "bad.vcd");
    let text = said(&[&good, "--against", &bad]);
    let text = text.replace(dir.path().to_str().unwrap(), "DIR");
    let path = Path::new("../../testdata/look/answers/against.txt");
    if std::env::var("TICKWAVE_EXPECTED").is_ok_and(|v| v == "overwrite") {
        std::fs::write(path, &text).unwrap();
    }
    assert_eq!(text, std::fs::read_to_string(path).unwrap_or_default());
}

/// Of every capture there's a rule for, none differs from itself, whatever is wrong in it.
#[test]
fn no_capture_differs_from_itself() {
    let dir = tempfile::tempdir().unwrap();
    let mut captures = 0;
    for table in std::fs::read_dir("../../testdata/look").unwrap() {
        let table = table.unwrap().path();
        if table.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let table: Value = serde_json::from_slice(&std::fs::read(table).unwrap()).unwrap();
        // mixed.json has lengths and no captures.
        let tests = table["tests"].as_array().unwrap().iter();
        for test in tests.filter(|t| t["channels"].is_object()) {
            let path = at(&dir, "drawn.tickwave");
            std::fs::write(&path, drawn::recording(test)).unwrap();
            let answer = answer(&[&path, "--against", &path]);
            assert_eq!(answer["differ"], json!([]), "{}", test["name"]);
            captures += 1;
        }
    }
    assert!(captures > 50, "{captures}");
}

#[test]
fn a_recording_does_not_differ_from_itself() {
    let dir = tempfile::tempdir().unwrap();
    let one = HEALTHY.record(&dir, "one.vcd");
    let text = said(&[&one, "--against", &one]);
    assert!(
        line(
            &text,
            "Nothing differs: both hold the same, by their content id."
        )
        .is_some(),
        "{text}"
    );
    assert!(
        line(&text, "against one.vcd (the second): ").is_some(),
        "{text}"
    );
    // A second later.
    let two = Board {
        on: HEALTHY.on + 1_000_000_000,
        length: HEALTHY.length + 1_000_000_000,
        ..HEALTHY
    };
    let two = two.record(&dir, "two.vcd");
    let text = said(&[&one, "--against", &two]);
    assert!(
        line(&text, "a time in two.vcd is 1000 ms later").is_some(),
        "{text}"
    );
    assert!(
        line(&text, "Nothing differs that `look` measures.").is_some(),
        "{text}"
    );
    let text = said(&[&two, "--against", &one]);
    assert!(
        line(&text, "a time in one.vcd is 1000 ms earlier").is_some(),
        "{text}"
    );
}

// ---- Each thing that differs, and what is no difference ----

fn rises(at: i64) -> Value {
    json!({"from": at, "wave": []})
}

#[test]
fn an_interval_differs_by_more_than_a_tenth() {
    let board =
        |good: i64, reset: i64| json!({"A": rises(1000), "B": rises(good), "C": rises(reset)});
    let text = told(board(3000, 5000), board(3000, 5300));
    assert_eq!(
        differ(&text),
        ["C rises 2 us after B rises in one.tickwave, and 2.3 us after it in two.tickwave"]
    );
    assert!(
        line(&text, "The same: B rises 2 us after A rises").is_some(),
        "{text}"
    );
    let text = told(board(3000, 5000), board(3000, 5150));
    assert_eq!(differ(&text), [""; 0]);
    let near = "The same to within 7 %: C rises 2 us and 2.15 us after B rises; B rises 2 us after A rises";
    assert!(line(&text, near).is_some(), "{text}");
    // The other way round.
    let text = told(board(3000, 5000), board(5000, 3000));
    assert_eq!(
        differ(&text),
        [
            "C rises 2 us after B rises in one.tickwave, and 2 us before it in two.tickwave",
            "B rises 2 us after A rises in one.tickwave, and 4 us after it in two.tickwave"
        ]
    );
}

/// What comes after an edge that moved is held to the last that didn't, where that suits it.
#[test]
fn one_late_edge_is_said_once() {
    let board =
        |b: i64| json!({"A": rises(1000), "B": rises(b), "C": rises(9000), "D": rises(12_000)});
    let text = told(board(3000), board(8900));
    assert_eq!(
        differ(&text),
        ["B rises 2 us after A rises in one.tickwave, and 7.9 us after it in two.tickwave"]
    );
    assert!(
        line(&text, "C rises 8 us after A rises").is_some(),
        "{text}"
    );
}

/// Two edges beside each other may each wait for one long before.
#[test]
fn an_edge_that_waits_for_an_earlier_one_says_so() {
    let board = |b: i64, c: i64| json!({"A": rises(1000), "B": rises(b), "C": rises(c)});
    let text = told(board(901_000, 902_000), board(890_000, 903_000));
    let waits = "C rises 1 us after B rises in one.tickwave, and 13 us after it in two.tickwave. It may \
                 wait for another edge: after A rises it's 901 us and 902 us";
    assert_eq!(differ(&text), [waits]);
    let text = told(board(901_000, 902_000), board(901_000, 915_000));
    assert!(line(&text, "It may wait").is_none(), "{text}");
}

/// An edge lies within a tick of where it reads, and two of them within two.
#[test]
fn a_tick_is_no_difference() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, b: u64| {
        let path = at(&dir, name);
        let text = vcd(&[("A", false, vec![100]), ("B", false, vec![b])], 1000);
        std::fs::write(&path, text.replace("1ns", "10ns")).unwrap();
        path
    };
    let one = file("one.vcd", 104);
    let text = said(&[&one, "--against", &file("two.vcd", 106)]);
    assert_eq!(differ(&text), [""; 0], "{text}");
    let text = said(&[&one, "--against", &file("two.vcd", 107)]);
    assert_eq!(
        differ(&text),
        ["top.B rises 40 ns after top.A rises in one.vcd, and 70 ns after it in two.vcd"]
    );
}

#[test]
fn a_channel_that_does_nothing_in_one_differs() {
    let on = || ("A", false, vec![1000]);
    let one = [on(), ("X", false, vec![3000, 3500, 4200])];
    let none = [on(), ("X", false, vec![])];
    let text = dumped((&one, 90_000), (&none, 90_000), &[]);
    let does = "top.X: starts low, rises at 3 us, falls at 3.5 us, rises at 4.2 us in one.vcd; low \
                throughout in two.vcd";
    assert_eq!(differ(&text), [does]);
    // The other recording ended before that would have come.
    let text = dumped((&one, 90_000), (&none, 3100), &[]);
    assert_eq!(differ(&text), [""; 0], "{text}");
    let text = dumped((&none, 3100), (&one, 90_000), &[]);
    assert_eq!(differ(&text), [""; 0], "{text}");
    // A busy one.
    let clock: Vec<u64> = (0..400).map(|k| 3000 + 100 * k).collect();
    let text = dumped((&none, 90_000), (&[on(), ("X", false, clock)], 90_000), &[]);
    assert_eq!(
        differ(&text),
        ["top.X: low throughout in one.vcd; 400 edges from 3 us in two.vcd"]
    );
}

#[test]
fn a_level_of_its_own_differs() {
    let on = || ("A", false, vec![1000]);
    let at = |level| [on(), ("BOOT", level, vec![])];
    let text = dumped((&at(false), 9000), (&at(true), 9000), &[]);
    assert_eq!(
        differ(&text),
        ["top.BOOT: low throughout in one.vcd; high throughout in two.vcd"]
    );
    // Where a light that blinks was as the recording began says nothing.
    let blinks = |level, from: u64| {
        let edges = (0..8).map(|k| from + 1000 * k).collect();
        [on(), ("LED", level, edges)]
    };
    let text = dumped((&blinks(false, 700), 8000), (&blinks(true, 400), 8000), &[]);
    assert_eq!(differ(&text), [""; 0], "{text}");
}

#[test]
fn another_number_of_edges_differs() {
    let resets = |edges: &[u64]| [("A", false, vec![1000]), ("nRST", false, edges.to_vec())];
    let one = resets(&[3000]);
    let two = resets(&[3000, 50_000, 51_000]);
    let text = dumped((&one, 90_000), (&two, 90_000), &[]);
    let again = "top.nRST: starts low, rises at 3 us in one.vcd; starts low, rises at 3 us, falls at 50 us, \
                 rises at 51 us in two.vcd";
    assert_eq!(differ(&text), [again]);
    // It happens after the first has ended.
    let text = dumped((&one, 40_000), (&two, 90_000), &[]);
    assert_eq!(differ(&text), [""; 0], "{text}");
    // A clock that runs for half as long.
    let clock = |n: u64| {
        let edges = (0..n).map(|k| 3000 + 100 * k).collect();
        [("A", false, vec![1000]), ("CLK", false, edges)]
    };
    let text = dumped((&clock(400), 90_000), (&clock(200), 90_000), &[]);
    assert_eq!(
        differ(&text),
        ["top.CLK: 400 edges from 3 us in one.vcd; 200 edges from 3 us in two.vcd"]
    );
    let text = dumped((&clock(400), 90_000), (&clock(380), 90_000), &[]);
    assert_eq!(differ(&text), [""; 0], "{text}");
    let few = "Edges at other times, as other data would have them: top.CLK (400 and 380)";
    assert_eq!(under(&text, "What wasn't compared")[0], few);
}

/// A clock, on for `n` periods, whose pulses last `high` and `low`.
fn clock(n: usize, high: Value, low: Value) -> Value {
    json!({"from": 1000, "wave": [[n, high, low]]})
}

#[test]
fn a_clock_of_another_rate_differs() {
    let of = |n: usize, long: Value| json!({"CLK": clock(n, long.clone(), long)});
    let about = |least: i64, most: i64| json!({"any": [least, most]});
    let text = told(of(400, json!(1000)), of(395, json!(1013)));
    let slower = "CLK: pulses of 1 us in one.tickwave, 1.013 us in two.tickwave, 1.3 % longer";
    assert_eq!(differ(&text), [slower]);
    let text = told(of(400, json!(1013)), of(400, json!(1000)));
    assert!(
        differ(&text)[0].ends_with("1.013 us in one.tickwave, 1 us in two.tickwave, 1.3 % shorter")
    );
    // No more than a clock's rate moves by, and no more than its pulses vary by themselves.
    let text = told(of(400, json!(1000)), of(400, json!(1004)));
    assert_eq!(differ(&text), [""; 0], "{text}");
    let near = "The same to within 0.4 %: CLK: pulses of 1 us and 1.004 us";
    assert!(line(&text, near).is_some(), "{text}");
    let text = told(of(400, about(980, 1020)), of(400, about(993, 1033)));
    assert_eq!(differ(&text), [""; 0], "{text}");
    // Seen a few times, it isn't known how much they vary.
    let text = told(of(4, json!(1000)), of(4, json!(1050)));
    assert_eq!(differ(&text), [""; 0], "{text}");
    let text = told(of(4, json!(1000)), of(4, json!(1300)));
    assert_eq!(differ(&text).len(), 1, "{text}");
}

/// A clock waits between two bytes, or two transfers, much longer than its pulses are.
#[test]
fn what_a_clock_does_now_and_then_differs() {
    let with = |pulse: i64, bursts: u64, waits: &[i64]| {
        let pulses = json!([15, pulse, pulse]);
        let mut burst = vec![json!(bursts)];
        for wait in waits {
            burst.extend([pulses.clone(), json!(pulse), json!(wait)]);
        }
        burst.extend([pulses, json!(pulse), json!(900 * pulse)]);
        json!({"CLK": {"from": 1000, "wave": [burst]}})
    };
    let of = |bursts, waits: &[i64]| with(1000, bursts, waits);
    let text = told(of(30, &[2500]), of(30, &[26_000]));
    let waits = "CLK: now and then, pulses of 2.5 us in one.tickwave, 26 us in two.tickwave";
    assert!(differ(&text).contains(&waits), "{text}");
    for (why, one, two) in [
        ("by less than a tenth", of(30, &[2500]), of(30, &[2600])),
        ("by one tick", with(2, 30, &[4]), with(2, 30, &[5])),
        ("seen a few times", of(4, &[2500]), of(4, &[26_000])),
        (
            "twice as often, so another thing",
            of(30, &[2500]),
            of(30, &[26_000, 26_000]),
        ),
    ] {
        let text = told(one, two);
        assert!(!text.contains("now and then"), "{why}: {text}");
    }
}

#[test]
fn pulses_differ_high_and_low_by_themselves() {
    let of = |high: i64, low: i64| json!({"PWM": clock(300, json!(high), json!(low))});
    let text = told(of(300, 700), of(400, 600));
    assert_eq!(
        differ(&text),
        [
            "PWM: high pulses of 300 ns in one.tickwave, 400 ns in two.tickwave",
            "PWM: low pulses of 700 ns in one.tickwave, 600 ns in two.tickwave"
        ]
    );
    let text = told(of(300, 700), of(300, 600));
    assert_eq!(
        differ(&text),
        ["PWM: low pulses of 700 ns in one.tickwave, 600 ns in two.tickwave"]
    );
}

#[test]
fn a_line_of_another_rate_differs() {
    let log = |text: &[u8], bit| [("TX", true, uart(text, 1_000_000, bit))];
    let (one, other) = (
        b"boot: 3 sensors found, 21.5 degrees\r\n",
        b"boot: 4 sensors found, 19.8 degrees\r\n",
    );
    let end = 9_000_000;
    let text = dumped((&log(one, 8681), end), (&log(other, 8900), end), &[]);
    let rate =
        "top.TX: pulses of whole multiples of 8.681 us in one.vcd, 8.9 us in two.vcd, 2.5 % longer";
    assert_eq!(differ(&text), [rate]);
    let text = dumped((&log(one, 8681), end), (&log(other, 8681), end), &[]);
    assert_eq!(differ(&text), [""; 0], "{text}");
    let not = under(&text, "What wasn't compared");
    assert!(
        not[0].ends_with("What is said over UART on top.TX"),
        "{text}"
    );
    assert!(not[1].contains(": top.TX ("), "{text}");
}

#[test]
fn bursts_of_another_size_or_number_or_further_apart_differ() {
    let bursts = |n: usize, periods: usize, pause: i64| {
        json!({
            "A": {"from": 1000, "wave": []},
            "CLK": {"from": 200_000, "wave": [[n, [periods, 250, 250], 250, pause]]},
            "Z": {"from": 9_000_000, "wave": []}
        })
    };
    let alike = |n, periods, pause| {
        let text = told(bursts(20, 40, 90_000), bursts(n, periods, pause));
        assert_eq!(differ(&text), [""; 0], "{text}");
    };
    // The first of the clock's pauses is shorter than the time before it.
    alike(20, 40, 90_000);
    alike(21, 40, 90_000);
    alike(20, 41, 90_000);
    alike(20, 40, 95_000);
    // One poll more, of a few.
    let text = told(bursts(5, 40, 90_000), bursts(6, 40, 90_000));
    assert_eq!(differ(&text), [""; 0], "{text}");
    for ((n, periods, pause), says) in [
        (
            (10, 40, 90_000),
            "21 bursts in one.tickwave, 11 bursts in two.tickwave",
        ),
        (
            (20, 20, 90_000),
            "bursts of 82 edges in one.tickwave, bursts of 42 edges in two.tickwave",
        ),
        (
            (20, 40, 180_000),
            "90 us apart in one.tickwave, 180 us apart in two.tickwave",
        ),
    ] {
        let text = told(bursts(20, 40, 90_000), bursts(n, periods, pause));
        assert_eq!(differ(&text), [format!("CLK: {says}")], "{text}");
    }
}

/// `value` for a while, with some noise.
fn at_level(value: f64, times: i64) -> Value {
    json!({"value": value, "times": times, "noise": 0.01})
}

#[test]
fn a_level_differs_by_more_than_it_varies() {
    let rail = |high: f64| json!({"V": {"samples": [at_level(0.0, 900), at_level(high, 2000)]}});
    let text = told(rail(3.3), rail(2.9));
    assert_eq!(differ(&text).len(), 1, "{text}");
    assert!(differ(&text)[0].starts_with("V: keeps to 3.3"), "{text}");
    assert!(
        differ(&text)[0].contains(" in one.tickwave; keeps to 2.9"),
        "{text}"
    );
    let text = told(rail(3.3), rail(3.27));
    assert_eq!(differ(&text), [""; 0], "{text}");
    assert!(line(&text, "V: keeps to 3.3").is_some(), "{text}");
    // It never comes up.
    let text = told(rail(3.3), json!({"V": {"samples": [at_level(0.0, 2900)]}}));
    let never = "; goes from -10 mV to 10 mV and keeps to nothing near that in two.tickwave";
    assert!(differ(&text)[0].ends_with(never), "{text}");
}

#[test]
fn loads_of_another_size_or_number_differ() {
    let load = |n: i64, on: f64, every: i64| {
        let wave = json!([
            [n, at_level(0.1, every), at_level(on, 60)],
            at_level(0.1, 900)
        ]);
        json!({"D": {"from": 500, "wave": []}, "I": {"samples": wave}})
    };
    let of = |text: &str| {
        let differ = differ(text).into_iter().filter(|l| l.starts_with("I: "));
        differ.map(str::to_owned).collect::<Vec<_>>()
    };
    let text = told(load(20, 2.0, 900), load(20, 2.05, 900));
    assert_eq!(of(&text), [""; 0], "{text}");
    let text = told(load(20, 2.0, 900), load(20, 3.0, 900));
    assert!(
        of(&text).iter().any(|l| l.contains("I: a burst averages ")),
        "{text}"
    );
    let text = told(load(20, 2.0, 900), load(9, 2.0, 2000));
    assert!(
        of(&text).iter().any(|l| l.contains("20 bursts over ")),
        "{text}"
    );
    let text = told(load(20, 2.0, 900), load(20, 0.1, 900));
    assert!(
        of(&text)
            .iter()
            .any(|l| l.contains("none that high in two.tickwave")),
        "{text}"
    );
    // Without an edge to line them up by, how many there are tells nothing, but that there are none does.
    let alone = |n, on, every| json!({"I": load(n, on, every)["I"]});
    let text = told(alone(20, 2.0, 900), alone(9, 2.0, 900));
    assert_eq!(of(&text), [""; 0], "{text}");
    let text = told(alone(20, 2.0, 900), alone(20, 0.1, 900));
    assert!(
        of(&text)
            .iter()
            .any(|l| l.contains("none that high in two.tickwave")),
        "{text}"
    );
}

#[test]
fn a_follower_that_comes_later_differs() {
    let of = |by: [i64; 2]| {
        json!({
            "CLK": {"from": 1000, "wave": [[60, [40, 250, 250], 250, 9000]]},
            "DATA": {"after": "CLK", "edges": "falls", "by": by, "one_in": 3}
        })
    };
    let text = told(of([20, 20]), of([90, 90]));
    let later = "DATA: comes after CLK falls, 20 ns in one.tickwave, 90 ns in two.tickwave";
    assert!(differ(&text).contains(&later), "{text}");
    for (by, other) in [([20, 20], [21, 21]), ([40, 50], [48, 60])] {
        let text = told(of(by), of(other));
        assert!(line(&text, " after CLK falls").is_some(), "{text}");
        assert!(line(&text, "DATA: comes after").is_none(), "{text}");
    }
}

/// A line that picks up its neighbour in one, and is driven in the other.
#[test]
fn a_line_that_nothing_drives_in_one_differs() {
    let clock = json!({"from": 1000, "wave": [[60, [40, 250, 250], 250, 9000]]});
    let loose = json!({
        "CLK": clock,
        "X": {"after": "CLK", "edges": "rises", "by": [2, 8], "lasts": [6, 18], "one_in": 2}
    });
    let driven = json!({
        "CLK": clock, "X": {"after": "CLK", "edges": "falls", "by": [5, 5], "one_in": 3}
    });
    let says = "in two.tickwave only, nothing drives it, by the look of it: it picks up CLK";
    let text = told(driven, loose.clone());
    assert!(line(&text, says).is_some(), "{text}");
    let text = told(loose.clone(), loose);
    assert!(line(&text, "nothing drives it").is_none(), "{text}");
}

#[test]
fn what_is_unlike_the_rest_in_one_differs() {
    let dir = tempfile::tempdir().unwrap();
    // Spikes on a log, beside a relay's edges in one of them.
    let bursts = |spiked: bool| {
        let (mut log, mut relay) = (Vec::new(), Vec::new());
        for k in 0..16u64 {
            let edges = uart(
                b"tick 21.5 3.92 all well, 0 errors\r\n",
                1_000_000 + 9_000_000 * k,
                8681,
            );
            if k % 2 == 1 {
                let mut place = edges.windows(2).skip(40 + k as usize);
                let at = place.find(|w| w[1] - w[0] > 30_000).unwrap()[0] + 12_000;
                relay.push(at - 700);
                log.extend([at, at + 300].into_iter().filter(|_| spiked));
            }
            log.extend(edges);
        }
        log.sort_unstable();
        [("LOG", true, log), ("RELAY", false, relay)]
    };
    let file = |name: &str, spiked| {
        let path = at(&dir, name);
        std::fs::write(&path, vcd(&bursts(spiked), 150_000_000)).unwrap();
        path
    };
    let (spiked, clean) = (file("spiked.vcd", true), file("clean.vcd", false));
    for args in [
        [&*spiked, "--against", &clean],
        [&clean, "--against", &spiked],
    ] {
        let text = said(&args);
        let differ = differ(&text);
        assert!(
            differ[0].starts_with("In spiked.vcd only, top.LOG: 24 pulses that last"),
            "{text}"
        );
        assert!(
            differ[1].starts_with("All 8 lie within 700 ns of an edge of top.RELAY"),
            "{text}"
        );
    }
    let both = file("both.vcd", true);
    std::fs::write(&both, vcd(&bursts(true), 151_000_000)).unwrap();
    let text = said(&[&spiked, "--against", &both]);
    assert_eq!(differ(&text), [""; 0], "{text}");
}

#[test]
fn a_bus_that_only_one_can_be_read_on_differs() {
    let write: &[(u8, bool)] = &[(0xA0, true), (0x10, true), (0x5A, true)];
    let other: &[(u8, bool)] = &[(0xA0, true), (0x10, true), (0xC3, true)];
    let nobody: &[(u8, bool)] = &[(0xA0, false)];
    let bus = |messages: &[&[(u8, bool)]]| {
        let [scl, sda] = i2c(messages);
        [("SCL", true, scl.edges), ("SDA", true, sda.edges)]
    };
    let end = 15_000_000;
    let says = |one: &[Line], two: &[Line]| {
        let text = dumped((one, end), (two, end), &[]);
        let line = line(&text, "I2C, top.SCL").map(|l| l.trim().to_owned());
        (line, text)
    };
    let i2c_on = "I2C, top.SCL as scl and top.SDA as sda: ";
    let (line, text) = says(
        &bus(&[write; 6]),
        &bus(&[write, other, nobody, write, other, write]),
    );
    let expected = format!(
        "{i2c_on}6 transfers and 12 bytes in one.vcd; 6 transfers and 10 bytes, 1 not answered in two.vcd"
    );
    assert_eq!(line, Some(expected), "{text}");
    let (line, text) = says(
        &bus(&[write; 6]),
        &bus(&[write, other, other, write, other]),
    );
    assert_eq!(line, None, "{text}");
    // One in twenty that isn't answered is a difference, where all were in the other.
    let mut once = [write; 20];
    once[7] = nobody;
    let (line, text) = says(&bus(&[write; 20]), &bus(&once));
    assert!(
        line.is_some_and(|l| l.ends_with(", 1 not answered in two.vcd")),
        "{text}"
    );
    // Nobody drives it at all, or it wasn't recorded: that's said, and nothing of a protocol.
    let mut still = bus(&[write; 6]);
    still[0].2.clear();
    let (line, text) = says(&bus(&[write; 6]), &still);
    assert_eq!(line, None, "{text}");
    assert!(differ(&text)[0].starts_with("top.SCL: "), "{text}");
    let (line, text) = says(&bus(&[write; 6]), &bus(&[write; 6])[..1]);
    assert_eq!(line, None, "{text}");
    // Eight clocks in the last byte. Of many messages the rest still read, and it's said that one is wrong.
    let mut cut = bus(&[write; 20]);
    let last = cut[0].2.len() - 3;
    cut[0].2.drain(last..last + 2);
    let (line, text) = says(&bus(&[write; 20]), &cut);
    assert!(
        line.is_some_and(|l| l.ends_with(", 1 decoding error in two.vcd")),
        "{text}"
    );
    let mut cut = bus(&[write; 6]);
    let last = cut[0].2.len() - 3;
    cut[0].2.drain(last..last + 2);
    let (line, text) = says(&bus(&[write; 6]), &cut);
    let expected =
        format!("{i2c_on}6 transfers and 12 bytes in one.vcd; doesn't read as that in two.vcd");
    assert_eq!(line, Some(expected), "{text}");
    let (line, text) = says(&cut, &bus(&[write; 6]));
    let expected =
        format!("{i2c_on}doesn't read as that in one.vcd; 6 transfers and 12 bytes in two.vcd");
    assert_eq!(line, Some(expected), "{text}");
}

/// A register's number written with a STOP after it, where the other goes on with a repeated START: the
/// sensor may forget it.
#[test]
fn a_bus_whose_transfers_end_otherwise_differs() {
    let write: &[(u8, bool)] = &[(0x88, true), (0x10, true)];
    let read: &[(u8, bool)] = &[(0x89, true), (0x5A, true), (0x00, false)];
    let all = [write, read].repeat(12);
    let bus = |joined: fn(usize) -> bool| {
        let [scl, sda] = i2c_joined(&all, joined);
        [("SCL", true, scl.edges), ("SDA", true, sda.edges)]
    };
    let end = 30_000_000;
    let says = |one: fn(usize) -> bool, two: fn(usize) -> bool| {
        let text = dumped((&bus(one), end), (&bus(two), end), &[]);
        let line = line(&text, "I2C, top.SCL").map(|l| l.trim().to_owned());
        (line, text)
    };
    let (line, text) = says(|k| k % 2 == 0, |_| false);
    let expected = "I2C, top.SCL as scl and top.SDA as sda: 24 transfers and 36 bytes, 12 ended by a \
                    repeated START in one.vcd; 24 transfers and 36 bytes, none ended by a repeated \
                    START in two.vcd";
    assert_eq!(line.as_deref(), Some(expected), "{text}");
    assert_eq!(differ(&text)[0].trim(), expected, "it comes first: {text}");
    // The bytes of both aren't held against each other, and how to read them is said.
    for file in ["one.vcd", "two.vcd"] {
        let read = "-d i2c:scl=top.SCL,sda=top.SDA --list";
        let command =
            |l: &str| l.contains("tickwave decode") && l.contains(file) && l.ends_with(read);
        assert!(text.lines().any(command), "{text}");
    }
    let (line, text) = says(|k| k % 2 == 0, |k| k % 2 == 0);
    assert_eq!(line, None, "{text}");
    let (line, text) = says(|k| k == 0, |_| false);
    let once = "24 transfers and 36 bytes, 1 ended by a repeated START in one.vcd";
    assert!(line.is_some_and(|l| l.contains(once)), "{text}");
}

/// What couldn't be compared is said, for each reason there is.
#[test]
fn what_was_not_compared_is_said() {
    let one = json!({
        "A": {"from": 1000, "wave": []},
        "B": {"from": 2000, "wave": [500]},
        "Mixed": {"from": 3000, "wave": []},
        "Only 1": {"from": 5000, "wave": []},
        "Sweep": {"samples": [{"value": 1.0, "times": 3000, "noise": 1.0}]},
        "Z": {"from": 2500, "wave": []}
    });
    let mut two = one.clone();
    let channels = two.as_object_mut().unwrap();
    channels.remove("Only 1");
    channels["B"] = json!({"from": 2000, "wave": [{"lost": [100, 300, 100]}]});
    channels["Mixed"] = json!({"samples": [at_level(1.0, 3000)]});
    // The only busy line, so protocols were tried on this one alone.
    channels["Z"] = json!({"from": 2500, "wave": [[60, 11, 17]]});
    let text = told(one.clone(), two);
    assert_eq!(
        text.lines().nth(2),
        Some("Both have A, B, Mixed, Sweep and Z."),
        "{text}"
    );
    assert_eq!(
        text.lines().nth(3),
        Some("Only one.tickwave has Only 1."),
        "{text}"
    );
    let not = under(&text, "What wasn't compared");
    for says in [
        "Mixed: digital in one.tickwave, analog (V) in two.tickwave",
        "Samples that keep to no level and have no bursts: Sweep",
        "B: not recorded for 300 ns of two.tickwave, 2100 ns to 2400 ns",
        "Protocols other than UART, SWD, I2C and CAN",
    ] {
        assert!(not.contains(&says), "{says}: {text}");
    }
    let text = told(one.clone(), one);
    let not = under(&text, "What wasn't compared");
    assert_eq!(not.len(), 2, "{text}");
    assert!(
        !text.contains("Only one") && !text.contains("B: not recorded"),
        "{text}"
    );
    // A channel worked out from others, which look reads no values of.
    let energy = "../../web/fixtures/energy.tickwave";
    let text = said(&[energy, "--against", energy]);
    let derived = "Worked out from others, or not readable: P";
    assert!(
        under(&text, "What wasn't compared").contains(&derived),
        "{text}"
    );
}

#[test]
fn recordings_with_no_channel_in_common_are_not_compared() {
    let one = [("A", false, vec![1000, 2000])];
    let two = [("B", false, vec![1000, 2000])];
    let text = dumped((&one, 9000), (&two, 9000), &[]);
    let says = [
        "Both have no channel of the same name.",
        "Only one.vcd has top.A. Only two.vcd has top.B.",
        "",
        "So nothing was compared.",
        "",
        "Next",
    ];
    assert_eq!(
        text.lines().skip(2).take(6).collect::<Vec<_>>(),
        says,
        "{text}"
    );
}

/// Channels both have, and no edge of them to line the two up by.
#[test]
fn recordings_that_cannot_be_lined_up_compare_no_times() {
    // Two blinking lights, each begun in the middle of it.
    let blinks = |from: u64, period: u64| {
        let edges = (0..12).map(|k| from + period * k).collect();
        [("LED", true, edges), ("KEY", true, vec![])]
    };
    let text = dumped(
        (&blinks(300, 1000), 12_000),
        (&blinks(700, 1000), 12_000),
        &[],
    );
    assert!(line(&text, "They aren't lined up: ").is_some(), "{text}");
    assert_eq!(differ(&text), [""; 0], "{text}");
    // One has an edge less, as it began later, and that's no more to go by.
    let mut fewer = blinks(700, 1000);
    fewer[0].2.pop();
    let text = dumped((&blinks(300, 1000), 12_000), (&fewer, 12_000), &[]);
    assert!(line(&text, "top.LED: pulses of 1 us").is_some(), "{text}");
    assert!(line(&text, "Edges at other times").is_none(), "{text}");
    // It still says what doesn't depend on when.
    let text = dumped(
        (&blinks(300, 1000), 12_000),
        (&blinks(700, 1300), 15_500),
        &[],
    );
    let slower = "top.LED: pulses of 1 us in one.vcd, 1.3 us in two.vcd";
    assert_eq!(differ(&text), [slower], "{text}");
    // One that nothing happens in.
    let still = [("LED", true, vec![]), ("KEY", true, vec![])];
    let text = dumped((&blinks(300, 1000), 12_000), (&still, 12_000), &[]);
    let does = "top.LED: 12 edges from 0.3 us in one.vcd; high throughout in two.vcd";
    assert_eq!(differ(&text), [does], "{text}");
    assert!(line(&text, "They aren't lined up: ").is_some(), "{text}");
}

#[test]
fn an_empty_capture_is_held_to_one_with_edges() {
    let one = [("A", false, vec![1000]), ("B", false, vec![2000, 3000])];
    let empty = [("A", false, vec![]), ("B", false, vec![])];
    for (first, second, order) in [
        (&one, &empty, ["one", "two"]),
        (&empty, &one, ["two", "one"]),
    ] {
        let text = dumped((first, 9000), (second, 9000), &[]);
        let [does, still] = order;
        let of = |c: &str, edges: &str| {
            let said =
                format!("{c}: starts low, {edges} in {does}.vcd; low throughout in {still}.vcd");
            let other =
                format!("{c}: low throughout in {still}.vcd; starts low, {edges} in {does}.vcd");
            [said, other]
        };
        let differ = differ(&text);
        assert_eq!(differ.len(), 2, "{text}");
        assert!(
            of("top.A", "rises at 1000 ns").contains(&differ[0].to_owned()),
            "{text}"
        );
        let b = of("top.B", "rises at 2000 ns, falls at 3000 ns");
        assert!(b.contains(&differ[1].to_owned()), "{text}");
    }
    let text = dumped((&empty, 9000), (&empty, 9000), &[]);
    assert_eq!(differ(&text), [""; 0], "{text}");
}

/// A window is a stretch of FILE, and the same one of OTHER once they're lined up.
#[test]
fn a_window_is_the_same_stretch_of_both() {
    let of = |on: u64, pulses: u64| {
        let clock = (0..2 * pulses).map(|k| on + 4000 + 250 * k).collect();
        [("A", false, vec![on]), ("CLK", false, clock)]
    };
    let (one, two) = (of(1000, 40), of(3000, 40));
    let args = ["--window", "4500ns..9us"];
    let text = dumped((&one, 60_000), (&two, 60_000), &args);
    let compared = "Compared 4.5 us to 9 us of one.vcd with 6.5 us to 11 us of two.vcd.";
    assert!(line(&text, compared).is_some(), "{text}");
    assert_eq!(differ(&text), [""; 0], "{text}");
    let more = of(3000, 60);
    let whole = dumped((&one, 60_000), (&more, 60_000), &[]);
    assert_eq!(differ(&whole).len(), 1, "{whole}");
    let text = dumped((&one, 60_000), (&more, 60_000), &args);
    assert_eq!(differ(&text), [""; 0], "{text}");
    // What the other never recorded.
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, channels: &[Line], end| {
        let path = at(&dir, name);
        std::fs::write(&path, vcd(channels, end)).unwrap();
        path
    };
    let (a, b) = (
        file("a.vcd", &one, 30_000),
        file("b.vcd", &of(3000, 2), 8000),
    );
    let args = ["look", &a, "--against", &b, "--window", "15us..20us"];
    let (ok, out, err) = tickwave(&args);
    assert!(!ok && out.is_empty(), "{out}");
    let none = format!("--window: once the two are lined up, {b} has none of it");
    assert!(err.contains(&none), "{err}");
}

#[test]
fn channels_asked_for_are_what_is_compared() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, channels: &[Line]| {
        let path = at(&dir, name);
        std::fs::write(&path, vcd(channels, 90_000)).unwrap();
        path
    };
    let one = [
        ("A", false, vec![1000]),
        ("B", false, vec![2000]),
        ("C", false, vec![3000]),
    ];
    let two = [
        ("A", false, vec![1000]),
        ("B", false, vec![2600]),
        ("D", false, vec![3000]),
    ];
    let (a, b) = (file("a.vcd", &one), file("b.vcd", &two));
    let text = said(&[&a, "--against", &b, "top.A"]);
    assert_eq!(text.lines().nth(2), Some("Both have top.A."), "{text}");
    assert_eq!(differ(&text), [""; 0], "{text}");
    let text = said(&[&a, "--against", &b, "top.B", "top.C"]);
    assert_eq!(text.lines().nth(3), Some("Only a.vcd has top.C."), "{text}");
    let interval = "top.B rises 1 us after top.A rises in a.vcd, and 1.6 us after it in b.vcd";
    assert_eq!(differ(&text), [interval], "{text}");
    // In neither, and with the file that --against wants left as a channel.
    let bin = env!("CARGO_BIN_EXE_tickwave");
    let run = |args: &[&str]| {
        let out = std::process::Command::new(bin).args(args).output().unwrap();
        (out.status.code(), String::from_utf8(out.stderr).unwrap())
    };
    let (code, err) = run(&["look", &a, "--against", &b, "top.E"]);
    assert_eq!(code, Some(5), "{err}");
    assert!(
        err.contains("no channel \"top.E\"") && !err.contains("--against"),
        "{err}"
    );
    let (code, err) = run(&["look", &a, &b]);
    assert_eq!(code, Some(5), "{err}");
    let hint = format!("To compare it with the file {b:?}, put --against before that");
    assert!(err.contains(&hint), "{err}");
}

/// Files of one name are told apart by their folders, and one file twice by which it is.
#[test]
fn recordings_named_alike_are_told_apart() {
    let dir = tempfile::tempdir().unwrap();
    let file = |folder: &str, b: u64| {
        std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        let path = at(&dir, &format!("{folder}/board.vcd"));
        let channels = [("A", false, vec![1000]), ("B", false, vec![b])];
        std::fs::write(&path, vcd(&channels, 90_000)).unwrap();
        path
    };
    let (works, fails) = (file("works", 2000), file("fails", 5000));
    let text = said(&[&fails, "--against", &works]);
    assert!(text.starts_with("fails/board.vcd: "), "{text}");
    let differ = differ(&text)[0].to_owned();
    assert!(
        differ.contains("in fails/board.vcd, and 1 us after it in works/board.vcd"),
        "{text}"
    );
    let text = said(&[&works, "--against", &works]);
    assert!(
        text.starts_with("board.vcd: ") && text.contains("board.vcd (the second)"),
        "{text}"
    );
}

/// Each time is in its own recording's ticks, whatever the other's are.
#[test]
fn recordings_of_other_timebases_compare() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, tick: &str, scale: u64, slower: u64| {
        let clock: Vec<u64> = (0..100)
            .map(|k| (3000 + 500 * k * slower / 100) / scale)
            .collect();
        let text = vcd(
            &[("A", false, vec![1000 / scale]), ("CLK", false, clock)],
            90_000 / scale,
        );
        let path = at(&dir, name);
        std::fs::write(&path, text.replace("1ns", tick)).unwrap();
        path
    };
    let fine = file("fine.vcd", "1ns", 1, 100);
    let coarse = file("coarse.vcd", "10ns", 10, 100);
    for args in [
        [&*fine, "--against", &coarse],
        [&coarse, "--against", &fine],
    ] {
        let text = said(&args);
        assert_eq!(differ(&text), [""; 0], "{text}");
        assert!(line(&text, "The same").is_some(), "{text}");
    }
    let slow = file("slow.vcd", "10ns", 10, 120);
    let text = said(&[&fine, "--against", &slow, "top.CLK"]);
    let slower = "top.CLK: pulses of 500 ns in fine.vcd, 600 ns in slow.vcd";
    assert!(differ(&text).contains(&slower), "{text}");
}

#[test]
fn a_name_in_a_comparison_does_nothing_to_a_terminal() {
    let name = "D\u{1b}[2J\u{202e}";
    let of = |b: u64| json!({"A": {"from": 1000, "wave": []}, name: {"from": b, "wave": []}});
    let dir = tempfile::tempdir().unwrap();
    let file = |folder: &str, b| {
        std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        let path = at(&dir, &format!("{folder}/{name}.tickwave"));
        std::fs::write(&path, drawn::recording(&json!({ "channels": of(b) }))).unwrap();
        path
    };
    let (one, two) = (file("one", 2000), file("two", 5000));
    for args in [
        &[&*one, "--against", &two][..],
        &[&one, "--against", &two, "--json"],
    ] {
        let text = said(args);
        assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text:?}");
        assert!(text.contains("D"), "{text:?}");
    }
    assert_eq!(answer(&[&one, "--against", &two])["in_both"][1], name);
}

/// Every command it gives runs as it's written, whatever the names hold.
#[test]
fn every_command_of_a_comparison_runs() {
    let dir = tempfile::tempdir().unwrap();
    let mut kinds = [0; 3];
    for (one, two) in [
        ("it's a $(name) & more.vcd", "-named.vcd"),
        ("a.vcd", "b.vcd"),
    ] {
        for (name, b) in [(one, 2000), (two, 5000)] {
            let channels = [("A", false, vec![1000]), ("-B 'x", false, vec![b])];
            std::fs::write(dir.path().join(name), vcd(&channels, 90_000)).unwrap();
        }
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .args(["look", one, &format!("--against={two}")])
            .current_dir(&dir)
            .output();
        let text = String::from_utf8(out.unwrap().stdout).unwrap();
        let ran = shared::run_commands(&dir, &text, ["look ", "render ", "decode "]);
        for (all, n) in kinds.iter_mut().zip(ran) {
            *all += n;
        }
        for k in 1..=2 {
            assert!(dir.path().join(format!("look-{k}.png")).exists(), "{text}");
            std::fs::remove_file(dir.path().join(format!("look-{k}.png"))).unwrap();
        }
    }
    assert_eq!(kinds, [4, 4, 0]);
}

/// What the text says is in the JSON, under names of its own.
#[test]
fn the_json_of_a_comparison() {
    let dir = tempfile::tempdir().unwrap();
    let board = Board {
        length: 60_000_000,
        ..HEALTHY
    };
    let good = board.record(&dir, "good.vcd");
    let bad = Board {
        on: 8_000_000,
        hold: 121_000,
        answers: false,
        ..board
    };
    let bad = bad.record(&dir, "bad.vcd");
    let text = said(&[&good, "--against", &bad, "--json"]);
    let version = env!("CARGO_PKG_VERSION");
    let starts = format!(
        r#"{{"format":"tickwave-answer/1","tickwave":"{version}","command":"look","recording":{{"name":"good.vcd","#
    );
    assert!(text.starts_with(&starts), "{text}");
    assert_eq!(text.lines().count(), 1, "{text}");
    let answer: Value = serde_json::from_str(&text).unwrap();
    let mut keys: Vec<&String> = answer.as_object().unwrap().keys().collect();
    let expected = [
        "against",
        "alike",
        "asked",
        "command",
        "compared",
        "differ",
        "format",
        "in_both",
        "lined_up",
        "not_compared",
        "recording",
        "tickwave",
    ];
    keys.sort();
    assert_eq!(keys, expected);
    assert_eq!(answer["lined_up"]["channel"], "top.VDD");
    assert_eq!(
        answer["lined_up"]["at"],
        json!({"recording": 5_000_000, "against": 8_000_000})
    );
    let interval = &answer["differ"][0];
    let lasts = json!({"recording": 2_100_000, "against": 121_000});
    assert_eq!(
        (&interval["what"], &interval["lasts"]),
        (&json!("interval"), &lasts)
    );
    let whats = answer["differ"].as_array().unwrap().iter();
    let whats: Vec<&str> = whats.map(|d| d["what"].as_str().unwrap()).collect();
    assert_eq!(whats, ["interval", "reading", "bursts"]);
    let read = json!({
        "recording": {"transfers": 12, "bytes": 24, "unanswered": 0, "joined": 0},
        "against": {"transfers": 13, "bytes": 0, "unanswered": 13, "joined": 0}
    });
    assert_eq!(answer["differ"][1]["read"], read);
    let same = said(&[&good, "--against", &good, "--json"]);
    let same: Value = serde_json::from_str(&same).unwrap();
    assert_eq!(same["differ"], json!([]));
}

/// A list stops at forty rows and says how many it leaves out.
#[test]
fn a_long_list_of_differences_is_cut() {
    let of = |late: i64| {
        let lines = (0..60).map(|k| {
            (
                format!("D{k:02}"),
                json!({"from": 1000 * (k + 1) + late * k, "wave": []}),
            )
        });
        Value::Object(lines.collect())
    };
    let text = told(of(0), of(300));
    // Each is held to the last edge that hasn't moved, which is the first.
    assert_eq!(under(&text, "What differs").len(), 41, "{text}");
    assert_eq!(
        under(&text, "What differs")[40],
        "and 19 more differences, which --json gives"
    );
}

/// 20 million edges, twice, which would take 320 MB if they were held.
#[cfg(target_os = "linux")]
#[test]
fn two_long_captures_are_compared_in_128_mib() {
    let burst = "../../web/fixtures/burst.tickwave";
    let peak = shared::peak(&[burst, "--against", burst]);
    assert!(peak < 128, "{peak} MiB");
}

/// A switch that somebody pressed says nothing of the board, but that it wasn't compared is said.
#[test]
fn a_few_edges_at_other_times_are_not_passed_over() {
    let of = |keys: &[u64]| [("A", false, vec![9000]), ("KEY", false, keys.to_vec())];
    let one = of(&[1000, 4000, 13_000, 21_000, 22_500]);
    let other = of(&[2000, 14_000, 15_000, 19_000, 24_000]);
    let says = "Edges at other times, as other data would have them: top.KEY (5 and 5)";
    let text = dumped((&one, 25_000), (&other, 25_000), &[]);
    assert_eq!(differ(&text), [""; 0], "{text}");
    assert!(
        under(&text, "What wasn't compared").contains(&says),
        "{text}"
    );
    let text = dumped((&one, 25_000), (&one, 25_000), &[]);
    assert!(line(&text, "top.KEY (").is_none(), "{text}");
}

/// What one of them had no chance to see is no difference: it lies outside the window, after the end of
/// one, or where one lost samples.
#[test]
fn what_one_could_not_have_seen_is_no_difference() {
    let of = |b: u64| {
        [
            ("A", false, vec![1000]),
            ("B", false, vec![b]),
            ("C", false, vec![30_000]),
        ]
    };
    let silent = |text: &str| assert_eq!(differ(text), [""; 0], "{text}");
    let text = dumped((&of(20_000), 40_000), (&of(25_000), 40_000), &[]);
    assert_eq!(differ(&text).len(), 1, "{text}");
    let window = ["--window", "500ns..10us"];
    silent(&dumped(
        (&of(20_000), 40_000),
        (&of(25_000), 40_000),
        &window,
    ));
    // Within the window in one, and just past its end in the other.
    silent(&dumped((&of(9900), 40_000), (&of(10_100), 40_000), &window));
    let clock = |n: u64| {
        let edges = (0..n).map(|k| 50_000 + 100 * k).collect();
        [("A", false, vec![1000]), ("CLK", false, edges)]
    };
    silent(&dumped((&clock(0), 40_000), (&clock(100), 90_000), &[]));
    let text = dumped((&clock(0), 90_000), (&clock(100), 90_000), &[]);
    assert_eq!(differ(&text).len(), 1, "{text}");
    // Samples lost where an edge was, and where some bursts were.
    let lost = |known: i64| json!({"lost": [100, known, 100]});
    let text = told(
        json!({"A": {"from": 1000, "wave": []}, "X": {"from": 3000, "wave": [500, 700]}}),
        json!({"A": {"from": 1000, "wave": []}, "X": {"from": 3000, "wave": [lost(900)]}}),
    );
    silent(&text);
    assert!(
        line(&text, "X: not recorded for 900 ns of two.tickwave").is_some(),
        "{text}"
    );
    let bursts = |n: usize, rest: Value| {
        let clock = json!([[n, [40, 250, 250], 250, 90_000], rest]);
        json!({"A": {"from": 1000, "wave": []}, "CLK": {"from": 200_000, "wave": clock}})
    };
    let ten = json!([10, [40, 250, 250], 250, 90_000]);
    silent(&told(bursts(20, ten), bursts(20, lost(1_100_000))));
}

/// A recording twice as long has twice as much on lines that were busy all the time.
#[test]
fn how_much_there_is_does_not_differ_where_they_are_not_lined_up() {
    let clock = |n: usize| json!({"CLK": {"from": 100, "wave": [[n, 250, 250]]}});
    let bursts =
        |n: usize| json!({"CLK": {"from": 100, "wave": [[n, [40, 250, 250], 250, 90_000]]}});
    for (one, two) in [(clock(400), clock(200)), (bursts(20), bursts(10))] {
        let text = told(one, two);
        assert!(line(&text, "They aren't lined up").is_some(), "{text}");
        assert_eq!(differ(&text), [""; 0], "{text}");
    }
}

/// The width of a pulse is the time between its edges, and is told as that.
#[test]
fn a_pulse_of_another_width_is_said_once() {
    let of = |width: u64| {
        [
            ("A", false, vec![1000]),
            ("X", false, vec![3000, 3000 + width]),
        ]
    };
    let text = dumped((&of(500), 90_000), (&of(900), 90_000), &[]);
    let wide = "top.X falls (its edge 2) 500 ns after top.X first rises in one.vcd, and 900 ns after it in two.vcd";
    assert_eq!(differ(&text), [wide], "{text}");
}

/// Bytes of other bits have more edges or fewer in the same time.
#[test]
fn messages_of_other_bytes_do_not_differ() {
    let of = |byte: u8| {
        let message = |k: u64| uart(&[byte; 24], 1_000_000 + 9_000_000 * k, 8681);
        [("TX", true, (0..12).flat_map(message).collect())]
    };
    let text = dumped((&of(0x55), 110_000_000), (&of(0x0F), 110_000_000), &[]);
    let text = text.replace(" pulses of whole", "");
    assert!(!text.contains("bursts of"), "{text}");
}

/// A strobe rises and falls after one edge of its clock, and so has two lags, each held to its own.
#[test]
fn each_lag_is_held_to_its_own() {
    let of = |lasts: i64| {
        json!({
            "CLK": {"from": 1000, "wave": [[60, [40, 250, 250], 250, 9000]]},
            "STB": {"after": "CLK", "edges": "rises", "by": [12, 12], "lasts": [lasts, lasts], "one_in": 3}
        })
    };
    let text = told(of(60), of(60));
    assert_eq!(differ(&text), [""; 0], "{text}");
    for says in ["STB 12 ns after CLK rises", "STB 72 ns after CLK rises"] {
        assert!(line(&text, says).is_some(), "{says}: {text}");
    }
    let text = told(of(60), of(100));
    let later = "STB: comes after CLK rises, 72 ns in one.tickwave, 112 ns in two.tickwave";
    let lags: Vec<&str> = differ(&text)
        .into_iter()
        .filter(|l| l.contains("comes after"))
        .collect();
    assert_eq!(lags, [later], "{text}");
    // One recording begins within a strobe and the other ends within one, so one has a fall more and the
    // other a rise.
    let burst = |b: u64| (0..82).map(move |k| 30_000 + 30_000 * b + 250 * k);
    let clock: Vec<u64> = (0..20).flat_map(burst).collect();
    let after = |from: usize, lags: [u64; 2]| {
        let edges = clock.iter().skip(from).step_by(14);
        edges
            .flat_map(|t| lags.map(|lag| t + lag))
            .collect::<Vec<_>>()
    };
    let strobe = after(0, [12, 72]);
    let of = |starts, edges: &[u64]| {
        [
            ("CLK", false, clock.clone()),
            ("STB", starts, edges.to_vec()),
        ]
    };
    let (one, two) = (
        of(true, &strobe[1..]),
        of(false, &strobe[..strobe.len() - 1]),
    );
    let text = dumped((&one, 700_000), (&two, 700_000), &[]);
    assert!(line(&text, "STB: comes after").is_none(), "{text}");
    assert!(
        line(&text, "top.STB 12 ns after top.CLK rises").is_some(),
        "{text}"
    );
    // After a rise and after a fall in one, and twice after a rise in the other.
    let mut other = [after(0, [72, 72]), after(7, [5, 5])].concat();
    other.sort_unstable();
    other.dedup();
    let text = dumped(
        (&of(false, &other), 700_000),
        (&of(false, &strobe), 700_000),
        &[],
    );
    assert!(line(&text, "STB: comes after").is_none(), "{text}");
}

/// The edge that lines them up is of a channel that was still before it, and does the same in both.
#[test]
fn some_edges_line_them_up_and_some_do_not() {
    let lined = |one: &[Line], two: &[Line]| {
        let text = dumped((one, 90_000), (two, 90_000), &[]);
        line(&text, "Lined up where ").map(|l| l.split(", at ").next().unwrap().to_owned())
    };
    let steps = |starts, edges: &[u64]| [("X", starts, edges.to_vec())];
    let clock = |from: u64, n: u64| [("CLK", false, (0..n).map(|k| from + 100 * k).collect())];
    let by = |what: &str| Some(format!("Lined up where {what}"));
    // Its pulse is longer than it was still before, but not than it's still after.
    let pulse = (steps(false, &[1000, 9000]), steps(false, &[1500, 9500]));
    assert_eq!(lined(&pulse.0, &pulse.1), by("top.X first rises"));
    // The other way round, and with a step more: which edge is which isn't known.
    assert_eq!(lined(&steps(false, &[3000]), &steps(true, &[3000])), None);
    assert_eq!(
        lined(&steps(false, &[3000]), &steps(false, &[500, 900, 4000])),
        None
    );
    // A clock that begins within the recording, and one that was on already.
    assert_eq!(
        lined(&clock(3000, 400), &clock(3000, 380)),
        by("top.CLK first rises")
    );
    assert_eq!(lined(&clock(50, 400), &clock(50, 400)), None);
}

/// Pulses in ones and twos: the pauses between them, of which there are more, are no pulses.
#[test]
fn a_pause_is_not_a_low_pulse() {
    let of = |low: i64| {
        let wave = json!([[20, 250, low, 250, low, 250, 800, 250, 90_000]]);
        json!({"A": {"from": 1000, "wave": []}, "CS": {"from": 200_000, "wave": wave}})
    };
    let text = told(of(300), of(400));
    let low = "CS: low pulses of 300 ns in one.tickwave, 400 ns in two.tickwave";
    assert!(differ(&text).contains(&low), "{text}");
}
