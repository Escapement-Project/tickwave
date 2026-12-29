//! `tickwave edges`: the rows it lists, what it says was left out, and how it ends.

mod common;
#[path = "common/look.rs"]
mod shared;

use std::process::{Command, Stdio};

use common::tickwave;
use serde_json::{Value, json};
use shared::{answer, at, draw, dump, line};
use tempfile::TempDir;

const ENERGY: &str = "../../web/fixtures/energy.tickwave";
const SWD: &str = "../../testdata/decoders/swd-wait-runs.tickwave";
const BURST: &str = "../../web/fixtures/burst.tickwave";

/// The exit status of `tickwave edges` with `args`, its output and its errors.
fn run(args: &[&str]) -> (i32, String, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tickwave"));
    let out = command.arg("edges").args(args).output().unwrap();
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
    assert_eq!(question["command"], "edges");
    let mut rows: Vec<Value> = lines.collect();
    let mut last = rows.pop().unwrap();
    Whole {
        asked: question["asked"].take(),
        rows,
        closing: last["closing"].take(),
    }
}

/// A channel that is low, has edges at 100 and 300, isn't recorded from 350 to 650, is high from
/// there, and has edges at 690 and 750, in 1750 ticks. B has edges at 50, 300 and 700.
fn gapped(dir: &TempDir) -> String {
    let lost = json!({"lost": [50, 300, 40], "then": "high"});
    draw(
        dir,
        json!({
            "A": {"from": 100, "wave": [200, lost, 60]},
            "B": {"starts": "high", "from": 50, "wave": [250, 400]}
        }),
    )
}

// ---- The rows ----

#[test]
fn each_edge_has_its_level_and_how_long_after_the_one_before_it_comes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dump(
        &dir,
        &[
            ("A", false, vec![100, 300, 700]),
            ("B", true, vec![300, 900]),
        ],
    );
    let row = |channel, tick: u64, level, since: Value| json!({"channel": channel, "tick": tick, "level": level, "since": since});
    let both = whole(&[&file, "top.B", "top.A"]);
    // Two at one time come in the order they're asked for.
    let rows = [
        row("top.A", 100, true, json!(null)),
        row("top.B", 300, false, json!(null)),
        row("top.A", 300, false, json!(200)),
        row("top.A", 700, true, json!(400)),
        row("top.B", 900, true, json!(600)),
    ];
    assert_eq!(both.rows, rows);
    let unknown = json!({"count": 0, "ticks": 0, "samples": 0, "first": []});
    let end = 1_000_900;
    assert_eq!(
        both.closing,
        json!({"rows": 5, "of": 5, "channels": [
            {"name": "top.B", "starts": true, "edges": 2, "known": [0, end], "unknown": unknown},
            {"name": "top.A", "starts": false, "edges": 3, "known": [0, end], "unknown": unknown},
        ]})
    );
    assert_eq!(
        both.asked,
        json!({"channels": ["top.B", "top.A"], "edges": ["edge", "edge"], "span": [0, end], "level_of": []})
    );

    // The falls alone are still timed from the rise before each.
    let falls = whole(&[&file, "top.A:fall", "top.B:rise"]);
    assert_eq!(falls.rows, [rows[2].clone(), rows[4].clone()]);
    assert_eq!(falls.asked["edges"], json!(["fall", "rise"]));
    // Both ways, or twice, is all of them.
    for args in [["top.A:fall", "top.A:rise"], ["top.A", "top.A:edge"]] {
        let all = whole(&[&file, args[0], args[1]]);
        assert_eq!(
            all.rows,
            [rows[0].clone(), rows[2].clone(), rows[3].clone()]
        );
        assert_eq!(all.asked["channels"], json!(["top.A"]));
    }

    // A window's first edge is timed from the one before the window.
    let part = whole(&[&file, "top.A", "--window", "300..700"]);
    assert_eq!(part.rows, [rows[2].clone()]);
    assert_eq!(part.closing["channels"][0]["starts"], true);
    // One that holds nothing says what the level is there.
    let none = whole(&[&file, "top.A", "--window", "301..700"]);
    assert_eq!((none.rows.len(), &none.closing["of"]), (0, &json!(0)));
    assert_eq!(none.closing["channels"][0]["starts"], false);
    assert!(none.asked["window"].is_null());
    let past = whole(&[&file, "top.A", "--window", "700ns..9s"]);
    assert_eq!(past.asked["span"], json!([700, end]));
    assert_eq!(past.asked["window"], json!([700, 9_000_000_000u64]));
    let text = said(&[&file, "top.A", "--window", "700ns..9s"]);
    let cut =
        "# Edges of top.A, from 0.7 us to 1000.9 us, which is all the recording has of the window";
    assert!(line(&text, cut).is_some(), "{text}");
}

#[test]
fn a_level_beside_an_edge_is_the_one_just_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = gapped(&dir);
    let levels = |args: &[&str]| {
        let rows = whole(&[&[&*file], args].concat()).rows;
        let of = |r: &Value| (r["tick"].as_i64().unwrap(), r["level_of"].clone());
        rows.iter().map(of).collect::<Vec<_>>()
    };
    let a = |level: Value| json!({"A": level});
    assert_eq!(
        levels(&["B", "--level-of", "A"]),
        // A falls at 300 too, and is high until then.
        [
            (50, a(json!(false))),
            (300, a(json!(true))),
            (700, a(json!(false)))
        ]
    );
    let both = levels(&["A:rise", "--level-of", "B", "--level-of", "A"]);
    assert_eq!(both[0], (100, json!({"B": false, "A": false})));
    assert_eq!(both[2], (650, json!({"B": true, "A": null})));
}

/// An analog channel's is its last sample before the edge, one taken at the same time left out, and
/// none where it isn't known. The closing says what it starts at.
#[test]
fn a_value_beside_an_edge_is_the_last_sample_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let table = dir.path().join("scope.csv");
    let rows = "Time (s),D,V\n0,1,1.5\n0.001,0,1.625\n0.002,1,2.5\n0.003,1,2.75\n0.004,0,0.5\n";
    std::fs::write(&table, rows).unwrap();
    let table = table.to_str().unwrap();
    // Each once, however often it is asked for.
    let beside = ["V", "D", "V"].map(|name| ["--level-of", name]).concat();
    let got = whole(&[&[table, "D"], &beside[..]].concat());
    assert_eq!(got.asked["level_of"], json!(["V", "D"]));
    let beside: Vec<&Value> = got.rows.iter().map(|r| &r["level_of"]).collect();
    let of = |v: f64, d: bool| json!({"V": v, "D": d});
    assert_eq!(beside, [&of(1.5, true), &of(1.625, false), &of(2.75, true)]);
    let told = &got.closing["channels"][1];
    assert_eq!((&told["name"], &told["starts"]), (&json!("V"), &json!(1.5)));
    assert!(told["edges"].is_null() && got.closing["channels"].as_array().unwrap().len() == 2);
    // From inside a gap there is none, and a channel worked out from others has one too.
    let got = whole(&[
        ENERGY,
        "DIO0",
        "--level-of",
        "V",
        "--level-of",
        "P",
        "--window",
        "9ms..11ms",
    ]);
    let beside: Vec<&Value> = got.rows.iter().map(|r| &r["level_of"]).collect();
    let known = |v: &Value| v["V"].is_number() && v["P"].is_number();
    assert!(known(beside[0]) && known(beside[1]), "{beside:?}");
    assert_eq!(beside[2], &json!({"V": null, "P": null}));
    // The text has it in the channel's unit.
    let text = said(&[ENERGY, "DIO0", "--level-of", "V", "--window", "1ms..3ms"]);
    assert_eq!(
        line(&text, "# tick").unwrap().trim_end(),
        "# tick  time        channel  to    after     V before"
    );
    assert!(
        line(&text, "100000")
            .unwrap()
            .ends_with("1.042 ms  3.292 V"),
        "{text}"
    );
    assert!(
        line(&text, "# V: 3.291 V at the start, no gap").is_some(),
        "{text}"
    );
}

/// Nothing is timed across samples that were lost, and where they were is said.
#[test]
fn lost_samples_are_rows_and_nothing_is_measured_across_them() {
    let dir = tempfile::tempdir().unwrap();
    let file = gapped(&dir);
    let all = whole(&[&file, "A"]);
    let edge = |tick, level, since: Value| json!({"channel": "A", "tick": tick, "level": level, "since": since});
    let place = |tick, level: Value, since: Value| json!({"channel": "A", "tick": tick, "level": level, "since": since, "edge": false});
    let rows = [
        edge(100, true, json!(null)),
        edge(300, false, json!(200)),
        place(350, json!(null), json!(50)),
        place(650, json!(true), json!(null)),
        edge(690, false, json!(null)),
        edge(750, true, json!(60)),
    ];
    assert_eq!(all.rows, rows);
    let told = json!({"name": "A", "starts": false, "edges": 4, "known": [0, 1750],
        "unknown": {"count": 1, "ticks": 300, "samples": 0, "first": [[350, 650]]}});
    assert_eq!(all.closing, json!({"rows": 6, "of": 6, "channels": [told]}));
    // They're said among the rises alone too.
    let rises = whole(&[&file, "A:rise"]);
    let picked = [0, 2, 3, 5].map(|k: usize| rows[k].clone());
    assert_eq!(rises.rows, picked);
    assert_eq!(rises.closing["channels"][0]["edges"], 2);
    // A window that starts in them, or as they end, or after, starts with what is known there.
    for (window, starts, count) in [
        ("400..700", json!(null), 2),
        ("650..700", json!(true), 1),
        ("660..700", json!(true), 1),
    ] {
        let part = whole(&[&file, "A", "--window", window]);
        assert_eq!(part.closing["channels"][0]["starts"], starts, "{window}");
        assert_eq!(part.rows, rows[5 - count..5], "{window}");
    }
    let text = said(&[&file, "A"]);
    for says in [
        "350 ns  A        ?     50 ns     not recorded from here",
        "650 ns  A        high  ?         recorded from here",
        "# A: low at the start, 4 edges, not recorded for 300 ns: 350 ns to 650 ns",
    ] {
        assert!(line(&text, says).is_some(), "{says}: {text}");
    }
}

#[test]
fn a_channel_that_ends_early_or_is_never_known_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let file = draw(
        &dir,
        json!({
            "A": {"from": 10, "wave": [20], "ends": 500},
            "N": {"samples": [], "ends": 0},
            "Z": {"from": 1000, "wave": [100]}
        }),
    );
    let known = |channel: &Value| (channel["starts"].clone(), channel["known"].clone());
    for limit in ["1", "all"] {
        let all = whole(&[&file, "A", "N", "--level-of", "N", "--limit", limit]);
        assert_eq!(all.closing["of"], 3);
        let channels = &all.closing["channels"];
        assert_eq!(known(&channels[0]), (json!(false), json!([0, 500])));
        assert_eq!(known(&channels[1]), (json!(null), json!(null)));
        assert_eq!(channels[1]["unknown"]["first"], json!([[0, 2100]]));
        let last = json!({"channel": "A", "tick": 500, "level": null, "since": 470,
            "edge": false, "level_of": {"N": null}});
        assert!(limit == "1" || all.rows[2] == last, "{:?}", all.rows);
    }
    let text = said(&[&file, "N"]);
    let says = "# N: not known at the start, no edges, not recorded for 2.1 us: 0 ns to 2100 ns";
    assert!(line(&text, says).is_some(), "{text}");

    // Nor is there anything to list of it where it was merged in from a recording that starts later.
    let (later, both) = (at(&dir, "later.tickwave"), at(&dir, "both.tickwave"));
    std::fs::rename(&file, &later).unwrap();
    let first = gapped(&dir);
    let merge = ["merge", &first, &later, "--align", "2=700", "-o", &both];
    let (ok, _, err) = tickwave(&merge);
    assert!(ok, "{err}");
    for limit in ["3", "all"] {
        let none = whole(&[&both, "N", "--limit", limit]);
        assert_eq!((none.rows.len(), &none.closing["of"]), (0, &json!(0)));
    }
}

/// `info` has every gap's place, where `look` and `edges` say it is.
#[test]
fn info_has_the_gaps_that_edges_has() {
    let dir = tempfile::tempdir().unwrap();
    let lost = json!({"lost": [51, 300, 40], "then": "high"});
    let gapped = json!({"from": 101, "wave": [200, lost, 60, lost, 60, lost, 60]});
    let mut fast = gapped.clone();
    fast["ticks"] = json!(2);
    let file = draw(&dir, json!({"fast": fast, "slow": gapped}));
    let (_, info, _) = tickwave(&["info", &file, "--json"]);
    let info: Value = serde_json::from_str(&info).unwrap();
    let closing = whole(&[&file, "fast", "slow"]).closing;
    for k in [0, 1] {
        let places = &info["losses"][k]["places"];
        assert_eq!(places.as_array().unwrap().len(), 3);
        assert_eq!(places, &closing["channels"][k]["unknown"]["first"]);
    }
    // The text's paste into --window.
    let (_, text, _) = tickwave(&["info", &file]);
    let said = line(&text, "  fast")
        .unwrap()
        .split_once("in all: ")
        .unwrap();
    let (first, _) = said.1.split_once(", ").unwrap();
    let within = whole(&[&file, "fast", "--window", first]).closing;
    assert_eq!(within["channels"][0]["unknown"]["ticks"], 150, "{text}");
}

/// A source with ticks of its own: how long something lasts is exact where the place is rounded.
#[test]
fn a_length_is_its_sources_ticks() {
    let dir = tempfile::tempdir().unwrap();
    let file = draw(
        &dir,
        json!({
            "slow": {"from": 100, "wave": [50]},
            "fast": {"from": 301, "wave": [5, 100], "ticks": 2}
        }),
    );
    let rows = whole(&[&file, "fast"]).rows;
    let of = |k: usize| (rows[k]["tick"].as_i64().unwrap(), rows[k]["since"].as_f64());
    assert_eq!([of(1), of(2)], [(153, Some(2.5)), (203, Some(50.0))]);
}

#[test]
fn a_second_a_tick_and_a_femtosecond_a_tick_are_told_alike() {
    let dir = tempfile::tempdir().unwrap();
    for (unit, second) in [("1s", "3000 ms"), ("1fs", "0.003 ps")] {
        let file = at(&dir, "scaled.vcd");
        let dump = common::vcd(&[("A", false, vec![1, 3])], 9);
        std::fs::write(&file, dump.replace("1ns", unit)).unwrap();
        let rows = whole(&[&file, "top.A"]).rows;
        let of = |k: usize| (rows[k]["tick"].clone(), rows[k]["since"].clone());
        assert_eq!(
            [of(0), of(1)],
            [(json!(1), json!(null)), (json!(3), json!(2))]
        );
        let text = said(&[&file, "top.A"]);
        assert!(
            line(&text, &format!("  {second}  top.A")).is_some(),
            "{text}"
        );
        // The place pastes into --at.
        let there = whole(&[&file, "top.A", "--at", second]).rows;
        assert_eq!(there, [rows[1].clone()], "{unit}");
    }
}

// ---- What it's held to ----

/// Whether they come from the index or from reading, the counts are the same, and what is known is
/// what `look` says is. A short list is the start of the whole one.
#[test]
fn a_short_list_counts_what_the_whole_one_has() {
    let dir = tempfile::tempdir().unwrap();
    let gapped = gapped(&dir);
    let fixture = |name: &str| format!("../../web/fixtures/{name}.tickwave");
    let files = [
        (&*gapped, "A", "B", 1750),
        (&fixture("middle-gap"), "A", "B", 1_000_000),
        (&fixture("leading-gap"), "A", "B", 1_000_000),
        (&fixture("paged-gaps"), "A", "B", 1_000_000),
        (SWD, "SWCLK", "SWDIO", 1_040_010),
    ];
    for (file, a, b, length) in files {
        for (from, to) in [(0, 8), (1, 3), (2, 7), (5, 8), (3, 4)] {
            let window = format!("{}..{}", length * from / 8, length * to / 8);
            for which in ["", ":rise", ":fall"] {
                let a = format!("{a}{which}");
                let args = [file, &a, b, "--window", &window];
                let all = whole(&args);
                let of = all.rows.len();
                let edges = |r: &&Value| r["edge"].is_null();
                assert_eq!(all.closing["rows"], of, "{args:?}");
                let counts = [0, 1].map(|k| all.closing["channels"][k]["edges"].as_u64().unwrap());
                let listed = all.rows.iter().filter(edges).count() as u64;
                assert_eq!(counts[0] + counts[1], listed, "{args:?}");
                for limit in [0, 1, 3] {
                    let few = whole(&[&args[..], &["--limit", &limit.to_string()]].concat());
                    let rows = of.min(limit);
                    assert_eq!(few.rows, all.rows[..rows], "{args:?}");
                    assert_eq!(few.closing["rows"], rows, "{args:?}");
                    assert_eq!(few.closing["of"], of, "{args:?}");
                    assert_eq!(few.closing["channels"], all.closing["channels"], "{args:?}");
                }
            }
            let look = answer(&[file, "--window", &window]);
            let told = whole(&[file, a, b, "--window", &window]).closing;
            for k in [0, 1] {
                for key in ["name", "known", "unknown", "edges"] {
                    let (edges, look) = (&told["channels"][k][key], &look["channels"][k][key]);
                    assert_eq!(edges, look, "{file} {window} {key}");
                }
            }
        }
    }
}

/// 2 million edges, which would take 48 MB if they were held.
#[cfg(target_os = "linux")]
#[test]
fn a_long_list_is_written_in_64_mib() {
    let window = "1800000000001..1800004000001";
    let args = [BURST, "D", "--window", window, "--limit", "0"];
    assert_eq!(whole(&args).closing["of"], 2_000_000);
    let peak = shared::peak_of("edges", &[BURST, "D", "--window", window, "--json"]);
    assert!(peak < 64, "{peak} MiB");
}

// ---- The text ----

#[test]
fn the_text_is_a_table_that_says_what_it_leaves_out() {
    let dir = tempfile::tempdir().unwrap();
    let file = dump(
        &dir,
        &[
            ("CLK", false, (1..=60).map(|k| k * 5000).collect()),
            ("D", true, vec![12_000]),
        ],
    );
    let (status, text, err) = run(&[&file, "top.CLK", "--level-of", "top.D"]);
    assert_eq!(status, 0, "{err}");
    let lines: Vec<&str> = text.lines().collect();
    let [head, rest @ ..] = &lines[..] else {
        panic!("{text}")
    };
    let id = head.strip_prefix("# drawn.vcd: 1300 us, ticks of 1 ns, blake3:");
    assert!(id.is_some(), "{head}");
    assert_eq!(
        rest[..5],
        [
            "# Edges of top.CLK, from 0 us to 1300 us",
            "# tick   time         channel  to    after     top.D before",
            "   5000     5.000 us  top.CLK  high  ?         high",
            "  10000    10.000 us  top.CLK  low   5 us      high",
            "  15000    15.000 us  top.CLK  high  5 us      low",
        ]
    );
    assert_eq!(lines.len(), 3 + 40 + 3, "{text}");
    assert_eq!(
        lines[43..],
        [
            "# 40 of 60 rows: --limit all lists every one",
            "# top.CLK: low at the start, 60 edges, no gap recorded",
            "# top.D: high at the start, no gap recorded",
        ]
    );
    assert!(err.contains("40 of 60 rows: --limit all"), "{err}");
    // Only the rows start with no `#`.
    let rows = lines.iter().filter(|l| !l.starts_with('#')).count();
    assert_eq!(rows, 40);

    let all = said(&[&file, "top.CLK", "--limit", "all"]);
    assert!(line(&all, "# 60 of 60 rows").is_some(), "{all}");
    assert!(!all.contains("--limit"), "{all}");
    // JSON is whole unless a limit is given.
    assert_eq!(whole(&[&file, "top.CLK"]).rows.len(), 60);
    let count = said(&[&file, "top.CLK", "--limit", "0"]);
    assert!(count.lines().all(|l| l.starts_with('#')), "{count}");
    assert!(line(&count, "# 0 of 60 rows").is_some(), "{count}");
}

/// A name can't act on the terminal it's shown on.
#[test]
fn a_name_does_nothing_to_a_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let name = "D\u{1b}[2J\u{202e}\n";
    let file = draw(&dir, json!({name: {"from": 10, "wave": [20]}}));
    for args in [
        vec![&*file, name, "--level-of", name],
        vec![&*file, name, "--json"],
    ] {
        let text = said(&args);
        assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text:?}");
        assert_eq!(
            text.lines().filter(|l| !l.starts_with('#')).count(),
            if args.len() == 3 { 4 } else { 2 }
        );
    }
    let all = whole(&[&file, name, "--level-of", name]);
    assert_eq!(all.rows[1]["level_of"], json!({name: true}));
    let (_, _, err) = run(&[&file, "NO"]);
    assert!(!err.contains(['\u{1b}', '\u{202e}']), "{err:?}");
}

// ---- What it refuses, and how it ends ----

/// A channel is called by its whole name, or by what follows a scope or a file's name in it where no other
/// has the same there, as `decode` takes it.
#[test]
fn the_last_part_of_a_name_is_enough() {
    let dir = tempfile::tempdir().unwrap();
    let wave = json!({"from": 10, "wave": [20, 20, 20]});
    let names = json!({"x.A": wave, "y.A": wave, "x.B": wave, "C": wave, "x.C": wave});
    let file = draw(&dir, names);
    let asked = |name: &str| whole(&[&file, name]).asked["channels"][0].clone();
    assert_eq!(["B", "B:rise", "C"].map(asked), ["x.B", "x.B", "C"]);
    let level = whole(&[&file, "C", "--level-of", "B"]);
    assert_eq!(level.rows[0]["level_of"], json!({"x.B": false}));
    let (status, _, err) = run(&[&file, "A"]);
    assert_eq!(status, 5);
    assert!(
        err.contains("no channel \"A\"; the recording has [\"C\", \"x.A\","),
        "{err}"
    );
    // The others that read a capture take it the same way.
    let out = at(&dir, "b.svg");
    let commands: [&[&str]; 4] = [
        &["measure", &file, "B"],
        &["look", &file, "B"],
        &["look", &file, "B", "--against", &file],
        &[
            "render",
            &file,
            "--channel",
            "B",
            "--lengths",
            "x.B",
            "-o",
            &out,
        ],
    ];
    for args in commands {
        let (ok, said, err) = tickwave(args);
        let says = if args[0] == "render" {
            std::fs::read_to_string(&out).unwrap()
        } else {
            said
        };
        assert!(
            ok && says.contains("x.B") && !says.contains("y.A:"),
            "{args:?}: {err}{says}"
        );
    }
}

#[test]
fn a_name_that_reads_two_ways_is_refused_with_both() {
    let dir = tempfile::tempdir().unwrap();
    let wave = json!({"from": 10, "wave": [20]});
    let file = draw(
        &dir,
        json!({"A": wave, "A:rise": wave, "-D": wave, "B:x": wave, "C:": wave}),
    );
    let (status, out, err) = run(&[&file, "A:rise"]);
    assert_eq!((status, &*out), (2, ""), "{err}");
    for reading in [
        "the channel of that name",
        "a channel \"A\"",
        "\"A:rise:edge\"",
    ] {
        assert!(err.contains(reading), "{err}");
    }
    let named = |args: &[&str]| whole(&[&[&*file], args].concat()).asked;
    assert_eq!(named(&["A:rise:edge"])["channels"], json!(["A:rise"]));
    assert_eq!(named(&["A:rise:rise"])["edges"], json!(["rise"]));
    assert_eq!(named(&["B:x"])["channels"], json!(["B:x"]));
    assert_eq!(named(&["C:"])["channels"], json!(["C:"]));
    // One that begins as an option does comes after `--`, as in every command.
    let out = said(&["--json", "--", &file, "-D"]);
    assert!(out.contains("\"channels\":[\"-D\"]"), "{out}");
}

#[test]
fn what_is_not_there_exits_with_5_and_what_cannot_be_told_with_6() {
    let unavailable = "../../web/fixtures/unavailable.tickwave";
    for (args, status, says) in [
        (
            &[SWD, "swclk"][..],
            5,
            "no channel \"swclk\"; the recording has [\"SWCLK\", \"SWDIO\"]\n",
        ),
        (&[SWD, "swclk:rise"], 5, "no channel \"swclk\";"),
        (&[SWD, "SWCLK:up"], 5, "no channel \"SWCLK:up\";"),
        (&[SWD, "SWCLK", "--level-of", "D"], 5, "no channel \"D\";"),
        (&[ENERGY, "V"], 6, "channel \"V\" is analog"),
        (
            &[unavailable, "D", "--level-of", "V"],
            6,
            "channel V is unavailable to this reader",
        ),
        (
            &[ENERGY, "P"],
            6,
            "is worked out from I and V, and has no edges",
        ),
        (
            &[unavailable, "V"],
            6,
            "channel V is unavailable to this reader",
        ),
        (
            &[unavailable, "E"],
            6,
            "channel E is unavailable to this reader",
        ),
        (&[SWD], 2, "<CHANNEL"),
        (
            &[SWD, "SWCLK", "--limit", "few"],
            2,
            "a number of rows, or all",
        ),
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

/// Only a whole answer has a closing.
#[test]
fn an_answer_cut_off_has_no_closing() {
    let dir = tempfile::tempdir().unwrap();
    // A recording whose second half is damaged.
    let mut bytes = std::fs::read("../../web/fixtures/identify-swd.4k.tickwave").unwrap();
    bytes[3000..3064].fill(0xA5);
    let broken = at(&dir, "broken.tickwave");
    std::fs::write(&broken, bytes).unwrap();
    for json in [&[][..], &["--json"]] {
        let args = [&[&*broken, "SWCLK", "--limit", "all"], json].concat();
        let (status, out, err) = run(&args);
        assert_eq!(status, 1, "{err}");
        assert!(err.contains("broken.tickwave"), "{err}");
        assert!(out.lines().count() > 1000, "it fails half way");
        assert!(!out.contains("closing") && !out.contains(" rows"));
    }
    #[cfg(target_os = "linux")]
    {
        let full = std::fs::File::options()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .args(["edges", SWD, "SWCLK", "--json"])
            .stdout(full)
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{err}");
        assert!(err.contains("writing the answer"), "{err}");
        assert!(!err.contains("reading"), "{err}");
    }
}
