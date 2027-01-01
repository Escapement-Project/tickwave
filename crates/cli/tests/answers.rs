//! ANSWERS.md held to what `look`, `edges` and `measure` write with `--json`, both ways: every key of
//! every answer here is in a table there, with its type and with whether it can be `null` or missing, and
//! all that a table says comes in some answer. Its examples are what the program writes.

mod common;
#[path = "answers/doc.rs"]
mod doc;
#[path = "common/look.rs"]
mod shared;

use std::process::Command;

use common::{tickwave, uart, vcd};
use doc::Doc;
use serde_json::{Value, json};
use shared::{at, drawn, i2c};
use tempfile::TempDir;

const EVERY: (&str, usize) = ("what-every-answer-has", 0);
const LOOK: (&str, usize) = ("what-look-writes", 0);
const AGAINST: (&str, usize) = ("what-look---against-writes", 0);
/// The first line's, a row's and those of the last line's `closing`.
const EDGES: [(&str, usize); 3] = [
    ("what-edges-writes", 0),
    ("what-edges-writes", 1),
    ("what-edges-writes", 2),
];
const MEASURE: [(&str, usize); 3] = [
    ("what-measure-writes", 0),
    ("what-measure-writes", 1),
    ("what-measure-writes", 2),
];

fn document() -> String {
    std::fs::read_to_string("../../ANSWERS.md").unwrap()
}

/// Commands to run, each its arguments, and the captures drawn for them.
struct Asked {
    dir: TempDir,
    drawn: usize,
    commands: Vec<Vec<String>>,
}

impl Asked {
    fn ask(&mut self, args: &[&str]) {
        self.commands
            .push(args.iter().map(|a| (*a).to_owned()).collect());
    }

    fn file(&mut self, name: &str, bytes: impl AsRef<[u8]>) -> String {
        self.drawn += 1;
        let path = at(&self.dir, &format!("{}-{name}", self.drawn));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// A recording of `channels`, as testdata/look/README.md describes them.
    fn draw(&mut self, channels: &Value) -> String {
        let test = json!({ "channels": channels });
        self.file("drawn.tickwave", drawn::recording(&test))
    }

    fn dump(&mut self, channels: &[(&str, bool, Vec<u64>)], end: u64) -> String {
        self.file("dump.vcd", vcd(channels, end))
    }

    /// `look` at `channels`, and at the same with lengths that are no whole number of ticks.
    fn look_at(&mut self, channels: &Value) {
        for channels in [channels, &in_halves(channels)] {
            let file = self.draw(channels);
            self.ask(&["look", &file]);
        }
    }

    /// `look` at the first held against the second, and the other way round.
    fn compare(&mut self, one: &Value, two: &Value) {
        let [one, two] = [one, two].map(|c| self.draw(c));
        self.ask(&["look", &one, "--against", &two]);
        self.ask(&["look", &two, "--against", &one]);
    }
}

/// `channels` as an instrument with half a nanosecond a tick has them, beside another with a whole one.
/// Each length is half a tick of the recording's longer, so none is a whole number of those.
fn in_halves(channels: &Value) -> Value {
    fn longer(part: &mut Value) {
        match part {
            Value::Number(_) => *part = json!(2 * drawn::int(part) + 1),
            Value::Array(parts) => parts[1..].iter_mut().for_each(longer),
            _ => {}
        }
    }
    let mut channels = channels.clone();
    for (_, channel) in channels.as_object_mut().unwrap() {
        if let Some(wave) = channel["wave"].as_array_mut() {
            wave.iter_mut().for_each(longer);
        }
        channel["ticks"] = json!(2);
    }
    channels["~whole"] = json!({"from": 5000, "wave": []});
    channels
}

/// What each answer to `commands`, with `--json`, has that the document doesn't say, and what that says that none has.
fn wrong(doc: &Doc, commands: &[Vec<String>]) -> Vec<String> {
    let mut held = doc.held();
    for args in commands {
        let asked = args.join(" ");
        let args: Vec<&str> = args.iter().map(String::as_str).chain(["--json"]).collect();
        let (ok, out, err) = tickwave(&args);
        assert!(ok, "{asked}: {err}");
        let lines = out.lines().map(|l| serde_json::from_str(l).unwrap());
        let lines: Vec<Value> = lines.collect();
        let (first, rest) = lines.split_first().unwrap();
        let tables = match args[0] {
            "edges" => EDGES,
            "measure" => MEASURE,
            _ => {
                assert!(rest.is_empty(), "{asked}");
                let own = if first["against"].is_null() {
                    LOOK
                } else {
                    AGAINST
                };
                held.answer(&[EVERY, own], first, &asked);
                continue;
            }
        };
        held.answer(&[EVERY, tables[0]], first, &asked);
        let (last, rows) = rest.split_last().unwrap();
        for row in rows {
            held.answer(&[tables[1]], row, &asked);
        }
        assert_eq!(last.as_object().unwrap().len(), 1, "{asked}: {last}");
        held.answer(&[tables[2]], &last["closing"], &asked);
    }
    held.wrong()
}

/// The recordings in the repository: those of a bus, of an analog channel, with gaps, and one with a
/// channel that can't be read.
fn recordings(asked: &mut Asked) {
    let decoders = std::fs::read_dir("../../testdata/decoders").unwrap();
    let decoders = decoders.map(|f| f.unwrap().path().to_str().unwrap().to_owned());
    let mut files: Vec<String> = decoders.filter(|f| f.ends_with(".tickwave")).collect();
    assert!(files.len() > 5, "{files:?}");
    files.push("../../testdata/look/relay.tickwave".into());
    let fixtures = [
        "energy",
        "unavailable",
        "leading-gap",
        "middle-gap",
        "session50-cut",
    ];
    files.extend(fixtures.map(|f| format!("../../web/fixtures/{f}.tickwave")));
    for file in &files {
        asked.ask(&["look", file]);
    }
    let [energy, _, leading, middle, _] =
        fixtures.map(|f| format!("../../web/fixtures/{f}.tickwave"));
    let relay = "../../testdata/look/relay.tickwave";
    // Frames of CAN with no fault among them.
    asked.ask(&[
        "look",
        "../../testdata/decoders/can.tickwave",
        "--window",
        "2400us..3500us",
    ]);
    // Past the end, and in a gap.
    asked.ask(&["look", relay, "RELAY", "--window", "0..9s"]);
    asked.ask(&["look", &middle, "--window", "610us..620us"]);
    asked.ask(&["look", &energy, "V", "--window", "1800000..1900000"]);
    asked.ask(&["look", &energy, "--against", &energy, "--window", "0..9s"]);

    asked.ask(&[
        "edges",
        relay,
        "RELAY",
        "LOG:fall",
        "--level-of",
        "FAN",
        "--limit",
        "50",
    ]);
    asked.ask(&["edges", relay, "RELAY", "--window", "20ms..9s"]);
    asked.ask(&["edges", &middle, "B", "A:rise", "--level-of", "A"]);
    asked.ask(&["edges", &leading, "A", "--limit", "3"]);
    asked.ask(&["edges", &energy, "DIO0", "--level-of", "V"]);

    asked.ask(&[
        "measure",
        relay,
        "LOG",
        "--after",
        "RELAY:edge",
        "--window",
        "0..9s",
    ]);
    for (edge, after) in [("RELAY:fall", "RELAY:rise"), ("RELAY:rise", "RELAY:fall")] {
        asked.ask(&["measure", relay, edge, "--after", after]);
    }
    asked.ask(&["measure", relay, "LOG:fall", "--window", "0..9ms"]);
    asked.ask(&["measure", &energy, "V", "--between", "3.286V..3.29V"]);
    asked.ask(&[
        "measure",
        &energy,
        "V",
        "--between",
        "3.286V..3.29V",
        "--window",
        "1800000..1900000",
    ]);
}

/// The captures of testdata/look, which have what each of `look`'s rules says and leaves out.
fn captures(asked: &mut Asked) {
    let tables = std::fs::read_dir("../../testdata/look").unwrap();
    let tables = tables.map(|t| t.unwrap().path());
    for table in tables.filter(|t| t.extension().is_some_and(|e| e == "json")) {
        let table: Value = serde_json::from_slice(&std::fs::read(table).unwrap()).unwrap();
        for test in drawn::list(&table["tests"]) {
            // mixed.json has lengths and no captures.
            if test["channels"].is_object() {
                let file = asked.file("captures.tickwave", drawn::recording(test));
                asked.ask(&["look", &file]);
            }
        }
    }
}

fn level(value: f64, times: i64) -> Value {
    json!({"value": value, "times": times, "noise": 0.01})
}

/// What no recording has, by `look`.
fn looks(asked: &mut Asked) {
    let clock = json!({"from": 1000, "wave": [[60, [40, 250, 250], 250, 9000]]});
    let picked =
        json!({"after": "CLK", "edges": "rises", "by": [2, 8], "lasts": [7, 19], "one_in": 2});
    asked.look_at(&json!({"CLK": clock, "X": picked}));
    // An edge too many.
    let runs = json!([10, 250, 250]);
    let split = json!([runs, 39, 211, [30, 250, 250], 500, runs]);
    asked.look_at(&json!({"CLK": {"from": 1000, "wave": split}}));
    // A burst unlike the rest.
    let alike = json!([20, [40, 250, 250], 250, 90_000]);
    let odd = json!([
        alike,
        [200, 250, 250],
        250,
        90_000,
        alike,
        [40, 250, 250],
        250
    ]);
    asked.look_at(&json!({"CLK": {"from": 1000, "wave": odd}}));
    // Spikes on a serial line, which has bits of no whole number of ticks.
    let bits: Vec<Value> = (0..400)
        .map(|k| json!(8681 * (1 + k * k % 7 % 4) + k % 2))
        .collect();
    let spiked = [
        &bits[..],
        &[json!(4000), json!(300), json!(4381)],
        &bits[1..],
    ]
    .concat();
    asked.look_at(&json!({"LOG": {"starts": "high", "from": 1000, "wave": spiked}}));
    // More lines than are tried, and one that is never known.
    let line = |k: usize| {
        (
            format!("D{k}"),
            json!({"from": 1000 + k, "wave": [[90 - k, 311 + k, 407]]}),
        )
    };
    let mut lines: serde_json::Map<String, Value> = (0..17).map(line).collect();
    lines.insert("never".into(), json!({"samples": [], "ends": 0}));
    asked.look_at(&lines.into());

    let text = b"boot: clocks up, 3 sensors found. Temperature 21.5, battery 3.92 V\r\n";
    // Seven bits and a parity bit are eight bits too.
    let seven: Vec<u8> = text
        .iter()
        .map(|b| b | (b.count_ones() as u8 % 2) << 7)
        .collect();
    // A line that isn't a UART's until later.
    let steps = (0..6000u64).map(|k| 1_000_000 + 8681 * (6 * (k / 2) + 5 * (k % 2)));
    let later = (0..4).flat_map(|k| uart(text, 700_000_000 + 60_000_000 * k, 8681));
    for (line, end) in [
        (uart(&seven, 1_000_000, 8681), 9_000_000),
        (steps.chain(later).collect(), 900_000_000),
    ] {
        let file = asked.dump(&[("L", true, line)], end);
        asked.ask(&["look", &file]);
    }
}

/// Two recordings for each thing that can differ, and for each reason to compare nothing.
fn comparisons(asked: &mut Asked) {
    let rises = |at: i64| json!({"from": at, "wave": []});
    // An edge that moved, and waits for an earlier one. Another that did nothing in one.
    let board = |b: i64, c: i64| json!({"A": rises(1000), "B": rises(b), "C": rises(c)});
    asked.compare(&board(901_000, 902_000), &board(890_000, 903_000));
    let still = json!({"A": rises(1000), "B": {"samples": []}, "C": rises(902_000)});
    asked.compare(&board(901_000, 902_000), &still);
    let gone = json!({"A": rises(1000), "B": {"samples": [], "ends": 0}, "C": rises(902_000)});
    asked.compare(&board(901_000, 902_000), &gone);
    // The same, and it was only recorded from 5 us on.
    let one = asked.dump(
        &[("A", false, vec![1000]), ("B", false, vec![20_000])],
        90_000,
    );
    let late = vcd(&[("A", false, vec![1000]), ("B", false, vec![])], 90_000);
    let late = late
        .replace("\n0\"", "\nx\"")
        .replace("#90000", "#5000\n0\"\n#90000");
    let late = asked.file("late.vcd", late);
    asked.ask(&["look", &one, "--against", &late, "top.A", "top.B"]);

    // Lengths, in whole ticks and in halves.
    let clock = |high: i64, low: i64| json!({"CLK": {"from": 1000, "wave": [[400, high, low]]}});
    let burst = |n: i64, periods: i64, pause: i64| json!({"A": rises(1000), "CLK": {"from": 200_000, "wave": [[n, [periods, 250, 250], 250, pause]]}});
    for (one, two) in [
        (clock(1000, 1000), clock(1300, 1300)),
        (clock(1000, 1000), clock(1001, 1001)),
        (clock(300, 700), clock(400, 600)),
        (burst(20, 40, 90_000), burst(10, 40, 90_000)),
        (burst(20, 40, 90_000), burst(20, 20, 90_000)),
        (burst(20, 40, 90_000), burst(20, 40, 180_000)),
    ] {
        asked.compare(&one, &two);
        asked.compare(&in_halves(&one), &in_halves(&two));
    }
    let bits = |bit: u64| {
        let edges = uart(b"boot: 3 sensors found, 21.5 degrees\r\n", 1_000_000, bit);
        json!({"TX": {"starts": "high", "from": edges[0], "wave": edges.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>()}})
    };
    asked.compare(&bits(8681), &bits(8900));
    // A clock that waits now and then, its high and low pulses alike, and not.
    let waits = |low: i64, wait: [i64; 2]| {
        let wave = json!([[
            30,
            [15, 1000, low],
            wait[0],
            wait[1],
            [15, 1000, low],
            1000,
            900_000
        ]]);
        json!({"CLK": {"from": 1000, "wave": wave}})
    };
    asked.compare(&waits(1000, [1000, 2500]), &waits(1000, [1000, 26_000]));
    asked.compare(&waits(3000, [2000, 7000]), &waits(3000, [4000, 20_000]));

    // An analog channel's levels and bursts.
    let rail = |samples: Value| json!({"V": {"samples": samples}});
    let up = |high: f64| rail(json!([level(0.0, 900), level(high, 2000)]));
    asked.compare(&up(3.3), &up(2.9));
    asked.compare(&up(3.3), &rail(json!([level(0.0, 2900)])));
    let load = |n: i64, on: f64, every: i64| {
        let samples = json!([[n, level(0.1, every), level(on, 60)], level(0.1, 900)]);
        json!({"D": rises(500), "I": {"samples": samples}})
    };
    asked.compare(&load(20, 2.0, 900), &load(20, 3.0, 900));
    asked.compare(&load(20, 2.0, 900), &load(9, 2.0, 2000));
    asked.compare(&load(20, 2.0, 900), &load(20, 0.1, 900));

    // What follows a clock, and what only picks it up.
    let clocked = |x: Value| json!({"CLK": {"from": 1000, "wave": [[60, [40, 250, 250], 250, 9000]]}, "X": x});
    let after =
        |by: i64| clocked(json!({"after": "CLK", "edges": "falls", "by": [by, by], "one_in": 3}));
    let loose =
        json!({"after": "CLK", "edges": "rises", "by": [2, 8], "lasts": [7, 19], "one_in": 2});
    asked.compare(&after(20), &after(90));
    asked.compare(&after(5), &clocked(loose));

    // Spikes on a line in one, and a bus that only one can be read on.
    let spike = |spike: Value| json!({"CLK": {"from": 1000, "wave": [[20, 250, 250], spike, [30, 250, 250], 500, [20, 250, 250]]}});
    asked.compare(&spike(json!([1, 39, 211])), &spike(json!([1, 250, 250])));
    let write: &[(u8, bool)] = &[(0xA0, true), (0x10, true), (0x5A, true)];
    let nobody: &[(u8, bool)] = &[(0xA0, false)];
    let bus = |asked: &mut Asked, messages: &[&[(u8, bool)]], cut: usize| {
        let [mut scl, sda] = i2c(messages);
        let last = scl.edges.len() - 3;
        scl.edges.drain(last..last + cut);
        asked.dump(
            &[("SCL", true, scl.edges), ("SDA", true, sda.edges)],
            15_000_000,
        )
    };
    let [whole, silent, cut] = [
        ([write; 6], 0),
        ([write, write, nobody, write, write, write], 0),
        ([write; 6], 2),
    ]
    .map(|(messages, cut)| bus(asked, &messages, cut));
    for other in [&silent, &cut] {
        asked.ask(&["look", &whole, "--against", other]);
        asked.ask(&["look", other, "--against", &whole]);
    }

    // What isn't compared.
    let one = json!({
        "A": rises(1000), "B": {"from": 2000, "wave": [500]}, "Mixed": rises(3000), "Only": rises(5000),
        "Sweep": {"samples": [{"value": 1.0, "times": 3000, "noise": 1.0}]}, "Z": rises(2500)
    });
    let mut two = one.clone();
    two.as_object_mut().unwrap().remove("Only");
    two["B"] = json!({"from": 2000, "wave": [{"lost": [100, 300, 100]}]});
    two["Mixed"] = json!({"samples": [level(1.0, 3000)]});
    two["Z"] = json!({"from": 2500, "wave": [[60, 11, 17]]});
    asked.compare(&one, &two);
    let key = |at: [i64; 5]| {
        let wave: Vec<i64> = at.windows(2).map(|w| w[1] - w[0]).collect();
        json!({"A": rises(9000), "KEY": {"from": at[0], "wave": wave}})
    };
    asked.compare(
        &key([1000, 4000, 13_000, 21_000, 22_500]),
        &key([2000, 14_000, 15_000, 19_000, 24_000]),
    );
}

/// What `edges` and `measure` have of no recording there: rows of two instruments, and of a channel never
/// known, and of one channel of a capture.
fn rows(asked: &mut Asked) {
    let two = json!({
        "A": {"from": 100, "wave": [[10, 50, 50]]},
        "B": {"from": 301, "wave": [[9, 104, 100], [7, 400, 401]], "ticks": 2},
        "N": {"samples": [], "ends": 0},
        "V": {"samples": [[4, level(0.0, 5), level(1.5, 2), level(3.3, 6), level(1.5, 3)], level(3.3, 1), level(1.5, 1), level(3.3, 5), level(1.5, 2), level(0.0, 3), level(1.5, 3), level(0.0, 3)], "ticks": 2}
    });
    let file = asked.draw(&two);
    asked.ask(&["edges", &file, "A", "B", "N", "--level-of", "N"]);
    asked.ask(&["measure", &file, "B"]);
    asked.ask(&["measure", &file, "B", "--after", "A:rise"]);
    asked.ask(&["measure", &file, "B", "--level-of", "A"]);
    asked.ask(&["measure", &file, "B", "--level-of", "N"]);
    asked.ask(&["measure", &file, "N"]);
    asked.ask(&["measure", &file, "V", "--between", "0.5V..2.8V"]);
    let dump = asked.dump(&[("A", false, vec![10, 20]), ("B", false, vec![30])], 40);
    asked.ask(&["edges", &dump, "A"]);
}

/// Every key, its type and its `null` are in the document's tables, and all they have is in some answer.
#[test]
fn the_tables_are_what_the_answers_have() {
    let mut asked = Asked {
        dir: tempfile::tempdir().unwrap(),
        drawn: 0,
        commands: Vec::new(),
    };
    for ask in [recordings, captures, looks, comparisons, rows] {
        ask(&mut asked);
    }
    let wrong = wrong(&Doc::read(&document()), &asked.commands);
    let wrong = wrong
        .join("\n")
        .replace(asked.dir.path().to_str().unwrap(), "DIR");
    assert!(wrong.is_empty(), "\n{wrong}");
}

/// Each command in a block of the document, run where the repository's files are, writes what the next
/// block has. A line with an ellipsis stands for what was cut.
#[test]
fn the_examples_are_what_is_written() {
    let text = document();
    let packed = |text: &str| text.split_whitespace().collect::<String>();
    // The version is that of the day they were run.
    let version = |v: &str| format!("\"tickwave\":\"{v}\"");
    let blocks: Vec<&str> = text.split("\n```").skip(1).step_by(2).collect();
    assert_eq!(blocks.len(), 8);
    for example in blocks.chunks(2) {
        let command = example[0].strip_prefix("sh\ntickwave ").unwrap();
        let written = example[1].strip_prefix("json\n").unwrap();
        let mut run = Command::new(env!("CARGO_BIN_EXE_tickwave"));
        let run = run.args(command.split_whitespace()).current_dir("../..");
        let said = packed(&String::from_utf8(run.output().unwrap().stdout).unwrap());
        let said = said.replace(&version(env!("CARGO_PKG_VERSION")), &version("0.6.0"));
        let mut rest = said.as_str();
        let lines: Vec<&str> = written.lines().collect();
        for part in lines.split(|l| l.contains('…')) {
            let part = packed(&part.concat());
            let after = rest.split_once(&part).map(|(_, after)| after);
            rest = after.unwrap_or_else(|| panic!("{command}\nwrites\n{said}\nand not\n{part}"));
        }
    }
}
