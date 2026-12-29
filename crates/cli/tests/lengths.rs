//! `tickwave render --lengths`: its dots, held to what `tickwave edges` lists of the same capture and read
//! against the marks and the time axis of the picture itself.

mod common;
#[path = "common/look.rs"]
mod shared;

use std::process::Command;

use common::{tickwave, vcd};
use serde_json::{Value, json};
use shared::{at, draw, dump};
use tempfile::TempDir;

/// Device px to a CSS px, as `render` draws unless asked otherwise.
const SCALE: f64 = 2.0;
/// A dot's side, in device px.
const DOT: f64 = 2.0 * SCALE;
/// Lines of dots in a row.
const LINES: f64 = 43.0;

/// A row of lengths as the picture has it, in device px.
#[derive(Debug, PartialEq)]
struct Row {
    /// The plot's left and right.
    plot: [f64; 2],
    /// The marks with a label: how long each stands for, in seconds, and where it is.
    marks: Vec<(f64, f64)>,
    /// Every mark's hairline.
    rules: Vec<f64>,
    /// The left, top, width and height of each run of dots.
    runs: Vec<[f64; 4]>,
    /// Where the channel wasn't known, as its left and its width.
    washes: Vec<[f64; 2]>,
}

impl Row {
    /// The left and top of each dot.
    fn dots(&self) -> Vec<(f64, f64)> {
        let each = |r: &[f64; 4]| {
            let [x, y, across, _] = *r;
            (0..(across / DOT).ceil() as usize).map(move |k| (x + k as f64 * DOT, y))
        };
        self.runs.iter().flat_map(each).collect()
    }

    /// Where a pulse belongs that begins at `tick` of `window` and lasts `ticks` ns, by the plot's sides
    /// and the two marks farthest apart.
    fn place(&self, window: [i64; 2], (tick, ticks): (i64, f64)) -> (f64, f64) {
        let [left, right] = self.plot;
        let across = (tick - window[0]) as f64 / (window[1] - window[0]) as f64;
        let ((short, low), (long, high)) = (self.marks[0], self.marks[self.marks.len() - 1]);
        let up = (ticks / 1e9 / short).log10() / (long / short).log10();
        (left + across * (right - left), low + up * (high - low))
    }
}

/// Every number of `text`.
fn numbers(text: &str) -> Vec<f64> {
    let parts = text.split(|c: char| !c.is_ascii_digit() && c != '.');
    parts.filter_map(|p| p.parse().ok()).collect()
}

/// What an element's line has for `name`.
fn attribute<'a>(line: &'a str, name: &str) -> &'a str {
    let from = line.split_once(&format!(" {name}=\"")).unwrap().1;
    from.split_once('"').unwrap().0
}

fn seconds(label: &str) -> f64 {
    let (figure, unit) = label.split_once(char::is_whitespace).unwrap();
    let units = [
        ("ps", 1e-12),
        ("ns", 1e-9),
        ("µs", 1e-6),
        ("ms", 1e-3),
        ("s", 1.0),
    ];
    let unit = units
        .iter()
        .find(|u| u.0 == unit)
        .unwrap_or_else(|| panic!("{label:?}"))
        .1;
    figure.parse::<f64>().unwrap() * unit
}

/// Each row's name in a picture, from the top, and where the middle of its line is.
fn names(svg: &str) -> Vec<(String, f64)> {
    let named = |l: &&str| ["f-ink t600", "f-ink-2 t600"].iter().any(|c| l.contains(c));
    let name = |l: &str| {
        let name = l.split_once('>').unwrap().1.split_once('<').unwrap().0;
        // A name stands 4.5 CSS px under its row's middle.
        let y: f64 = attribute(l, "y").parse().unwrap();
        (name.to_owned(), y - 4.5 * SCALE)
    };
    svg.lines().filter(named).map(name).collect()
}

/// The rows of lengths of `file` drawn with `args`.
fn rows(file: &str, args: &[&str]) -> Vec<Row> {
    let (ok, svg, err) = tickwave(&[&["render", file, "-o", "-"], args].concat());
    assert!(ok, "{args:?}: {err}");
    let of = |class: &'static str| {
        let class = format!(" class=\"{class}\"");
        svg.lines().filter(move |l| l.contains(&class))
    };
    // The axis' line comes after every row's.
    let axis = numbers(attribute(of("s-hair").next_back().unwrap(), "d"));
    let half = (LINES * DOT + 12.0 * SCALE) / 2.0;
    let row = |middle: f64| {
        let here = |y: &f64| (y - middle).abs() < half;
        Row {
            plot: [axis[0], axis[2]],
            marks: of("f-ink-2 t400")
                .map(|l| {
                    let label = l.split_once('>').unwrap().1.split_once('<').unwrap().0;
                    // A label stands 4 CSS px under its mark.
                    let y: f64 = attribute(l, "y").parse().unwrap();
                    (label, y - 4.0 * SCALE)
                })
                .filter(|(_, y)| here(y))
                .map(|(label, y)| (seconds(label), y))
                .collect(),
            rules: of("s-hair")
                .flat_map(|l| numbers(attribute(l, "d")).into_iter().skip(1).step_by(4))
                .filter(here)
                .collect(),
            // High pulses, and low ones.
            runs: of("f-trace")
                .chain(of("f-ink-2").filter(|l| l.starts_with("<path")))
                .flat_map(|l| {
                    let all = numbers(attribute(l, "d"));
                    let runs = all.chunks(5).map(|c| [c[0], c[1], c[2], c[3]]);
                    runs.collect::<Vec<_>>()
                })
                .filter(|run| here(&run[1]))
                .collect(),
            washes: of("f-ink")
                .filter(|l| l.contains("fill-opacity=\"0.12\""))
                .map(|l| ["x", "width", "y"].map(|a| attribute(l, a).parse().unwrap()))
                .filter(|[_, _, top]| (top + half - middle).abs() < 1.0)
                .map(|[x, width, _]| [x, width])
                .collect(),
        }
    };
    let lengths = names(&svg)
        .into_iter()
        .filter(|(name, _)| name == "lengths");
    lengths.map(|(_, middle)| row(middle)).collect()
}

/// The one row of `file`'s channel `name`, whole.
fn only(file: &str, name: &str) -> Row {
    let mut rows = rows(file, &["--lengths", name]);
    assert_eq!(rows.len(), 1);
    rows.remove(0)
}

/// Channel `name`'s pulses as `edges` lists them: where each begins and how long it lasts, in ticks.
fn listed(file: &str, name: &str) -> Vec<(i64, f64)> {
    let (ok, out, err) = tickwave(&["edges", file, name, "--json"]);
    assert!(ok, "{err}");
    let lines = out.lines().map(|l| serde_json::from_str(l).unwrap());
    let edges: Vec<Value> = lines.filter(|l: &Value| !l["tick"].is_null()).collect();
    (edges.windows(2))
        .filter(|w| !w[1]["level"].is_null())
        .filter_map(|w| Some((w[0]["tick"].as_i64()?, w[1]["since"].as_f64()?)))
        .collect()
}

/// Holds the dots of `row` to the pulses that begin in `window`: each pulse has its dot, and each dot a
/// pulse. Gives how many pulses there are.
fn holds(row: &Row, window: [i64; 2], pulses: &[(i64, f64)], why: &str) -> usize {
    // A mark's hairline and a dot's edge are each on a whole px.
    let near = |at: f64, dot: f64| at > dot - 1.5 && at < dot + DOT + 1.5;
    let on = |p: (f64, f64), d: (f64, f64)| near(p.0, d.0) && near(p.1, d.1);
    let begin = pulses
        .iter()
        .filter(|p| (window[0]..window[1]).contains(&p.0));
    let places: Vec<_> = begin.map(|&p| (p, row.place(window, p))).collect();
    let dots = row.dots();
    for (pulse, at) in &places {
        assert!(
            dots.iter().any(|&d| on(*at, d)),
            "{why}: no dot for {pulse:?} at {at:?}"
        );
    }
    for &dot in &dots {
        assert!(
            places.iter().any(|p| on(p.1, dot)),
            "{why}: no pulse for the dot at {dot:?}"
        );
    }
    places.len()
}

/// Lengths over five decades, in no order; and shorter ones with two stretches lost, in ticks of half a ns.
#[test]
fn the_dots_are_where_edges_lists_the_pulses() {
    let dir = TempDir::new().unwrap();
    let decade = |ticks: i64| json!({"any": [ticks, 10 * ticks], "times": 1});
    let wide = json!([
        200,
        decade(10),
        decade(1000),
        decade(100),
        decade(100_000),
        decade(10_000)
    ]);
    let lost = json!({"lost": [700, 90_000, 400], "then": "high"});
    let some = json!({"any": [20, 9000], "times": 60});
    let wide = json!({"from": 5000, "wave": [wide]});
    let lost = json!({"ticks": 2, "from": 300, "wave": [some, lost, some, lost, some]});
    for (name, drawn) in [("wide", wide), ("lost", lost)] {
        // The recording ticks in whole ns, as the first channel does.
        let file = draw(&dir, json!({"K": {"from": 5, "wave": [5]}, name: drawn}));
        let pulses = listed(&file, name);
        // From the middle of one pulse to the middle of another, which are long enough to tell.
        let long: Vec<_> = pulses.iter().filter(|p| p.1 > 3000.0).collect();
        let middle = |k: usize| long[k].0 + long[k].1 as i64 / 2;
        let part = [middle(1), middle(long.len() - 2)];
        let whole = [0, i64::MAX];
        for (window, width) in [(whole, "960"), (part, "960"), (part, "480")] {
            let mut args = vec!["--lengths", name, "--width", width];
            let asked = format!("{}..{}", window[0], window[1]);
            let mut window = window;
            if window == whole {
                window[1] = shared::answer(&[&file])["recording"]["length"]
                    .as_i64()
                    .unwrap();
            } else {
                args.extend(["--window", &asked]);
            }
            let why = format!("{name}, {window:?} at {width}");
            let row = rows(&file, &args).remove(0);
            assert!(holds(&row, window, &pulses, &why) > 60, "{why}");
            // From the shortest to the longest.
            let tops = row.runs.iter().map(|r| r[1]);
            let (top, bottom) = (
                tops.clone().fold(f64::MAX, f64::min),
                tops.fold(0.0, f64::max),
            );
            assert_eq!(bottom - top, (LINES - 1.0) * DOT, "{why}");
        }
    }
    // The second of them is still there. What it lost isn't washed under the next channel.
    let args = [
        "--channel",
        "lost",
        "--channel",
        "K",
        "--lengths",
        "lost",
        "--lengths",
        "K",
    ];
    let [row, next] = &rows(&at(&dir, "drawn.tickwave"), &args)[..] else {
        panic!("two rows");
    };
    assert_eq!([row.washes.len(), next.washes.len()], [2, 0]);
    for &[x, width] in &row.washes {
        let inside = |d: &(f64, f64)| d.0 > x && d.0 + DOT < x + width;
        assert!(
            width > 5.0 * DOT && !row.dots().iter().any(inside),
            "{row:?}"
        );
    }
}

/// A million lengths, all alike, are one shape through the middle of the row. Nor does a clock that is
/// 4 % off now and then fill the row.
#[test]
fn a_steady_clock_is_a_line_across_the_middle() {
    let dir = TempDir::new().unwrap();
    let clock = |high| json!({"from": 0, "wave": [[500_000, high, 100]]});
    let off = only(&draw(&dir, json!({"CK": clock(104)})), "CK").dots();
    assert!(off.iter().all(|d| (d.1 - off[0].1).abs() <= DOT));
    let row = only(&draw(&dir, json!({"CK": clock(100)})), "CK");
    let [[x, y, across, tall]] = row.runs[..] else {
        panic!("{row:?}");
    };
    assert!(
        (x - row.plot[0]).abs() <= DOT && (x + across - row.plot[1]).abs() <= DOT,
        "{row:?}"
    );
    // 100 ns is the middle of its own decade, and has the only mark.
    assert_eq!(row.marks.len(), 1, "{row:?}");
    assert_eq!(row.marks[0].0, seconds("100 ns"));
    assert!((row.rules[0] - (y + tall / 2.0)).abs() <= 1.0, "{row:?}");
}

#[test]
fn one_pulse_is_one_dot_and_none_is_an_empty_row() {
    let dir = TempDir::new().unwrap();
    let file = dump(
        &dir,
        &[("one", false, vec![1000, 9000]), ("none", true, vec![4000])],
    );
    assert_eq!(only(&file, "top.one").dots().len(), 1);
    let none = only(&file, "top.none");
    assert_eq!(
        (none.runs.len(), none.rules.len(), none.marks.len()),
        (0, 0, 0)
    );
    // The pulse begins before this window, and ends in it.
    let cut = rows(&file, &["--lengths", "top.one", "--window", "2us..10us"]);
    assert_eq!(cut[0].runs.len(), 0);
    // It begins where this one ends.
    let before = rows(&file, &["--lengths", "top.one", "--window", "0us..1us"]);
    assert_eq!(before[0].runs.len(), 0);
}

/// So near the window's end that a double has the same place for both.
#[test]
fn a_pulse_at_the_end_of_a_long_window_keeps_to_its_line() {
    let dir = TempDir::new().unwrap();
    let file = dump(&dir, &[("D", false, vec![1000, 1100])]);
    let window = format!("--window={}..1001", i64::MIN / 8);
    let row = &rows(&file, &["--lengths", "top.D", &window])[0];
    let [[x, y, ..]] = row.runs[..] else {
        panic!("{row:?}");
    };
    assert_eq!(x + DOT, row.plot[1]);
    assert!((row.rules[0] - (y + DOT / 2.0)).abs() <= 1.0, "{row:?}");
}

/// The labels keep off one another over nine decades, and off the row's name in a narrow picture.
#[test]
fn no_label_lies_over_another() {
    let dir = TempDir::new().unwrap();
    let wave: Vec<i64> = (0..9).map(|p| 10_i64.pow(p)).collect();
    let file = draw(&dir, json!({"D": {"from": 0, "wave": wave}}));
    let row = only(&file, "D");
    assert_eq!(row.rules.len(), 9);
    let apart = |w: &[(f64, f64)]| w[0].1 - w[1].1;
    assert!(
        row.marks.len() >= 3 && row.marks.windows(2).all(|w| apart(w) >= 11.0 * SCALE),
        "{row:?}"
    );

    let args = [
        "render",
        &file,
        "--lengths",
        "D",
        "--width",
        "200",
        "-o",
        "-",
    ];
    // The marks leave the name less room than it needs.
    let (name, _) = &names(&tickwave(&args).1)[1];
    let cut = name.strip_suffix('…').expect("a cut name");
    assert!("lengths".starts_with(cut) && !cut.is_empty(), "{name}");
}

/// Two edges may share a tick. That pulse is drawn as one tick long, with the rest where they belong.
#[test]
fn a_pulse_of_no_ticks_has_its_dot() {
    let dir = TempDir::new().unwrap();
    let file = draw(
        &dir,
        json!({"D": {"from": 1000, "wave": [10_000, 0, 10_000]}}),
    );
    let pulses = [(1000, 10_000.0), (11_000, 1.0), (11_000, 10_000.0)];
    assert_eq!(holds(&only(&file, "D"), [0, 22_000], &pulses, "D"), 3);
}

#[test]
fn ticks_of_a_second_are_marked_in_seconds() {
    let dir = TempDir::new().unwrap();
    let file = at(&dir, "slow.vcd");
    let slow = vcd(&[("D", false, vec![10, 11, 21, 121, 1121])], 2000);
    std::fs::write(&file, slow.replace("1ns", "1s")).unwrap();
    let row = only(&file, "top.D");
    let marks: Vec<f64> = row.marks.iter().map(|m| m.0).collect();
    assert_eq!(marks, [1.0, 10.0, 100.0, 1000.0]);
    let ns = 1e9;
    let pulses = [
        (10, ns),
        (11, 10.0 * ns),
        (21, 100.0 * ns),
        (121, 1000.0 * ns),
    ];
    assert_eq!(holds(&row, [0, 2000], &pulses, "slow"), 4);
}

/// Each row of lengths is under its own channel's, and a channel that isn't shown otherwise comes with it.
#[test]
fn a_row_goes_under_its_channel() {
    let dir = TempDir::new().unwrap();
    let edges = |step: u64| (1..90).map(|k| k * step).collect();
    let file = dump(
        &dir,
        &[
            ("A", false, edges(100)),
            ("B", false, edges(130)),
            ("C", false, edges(70)),
        ],
    );
    let drawn = |args: &[&str]| tickwave(&[&["render", &file, "-o", "-"], args].concat()).1;
    let names = |args: &[&str]| -> Vec<String> {
        names(&drawn(args))
            .into_iter()
            .map(|(name, _)| name)
            .collect()
    };
    let both = ["--lengths", "top.C", "--lengths", "top.A"];
    assert_eq!(
        names(&both),
        ["top.A", "lengths", "top.B", "top.C", "lengths"]
    );
    let with = ["--channel", "top.B", "--lengths", "top.A"];
    assert_eq!(names(&with), ["top.B", "top.A", "lengths"]);
}

/// A channel without edges is refused as `edges` refuses it, and nothing is written.
#[test]
fn a_channel_without_edges_is_refused_as_edges_refuses_it() {
    let dir = TempDir::new().unwrap();
    let file = draw(
        &dir,
        json!({"V": {"samples": [{"value": 3.3, "times": 50}]}}),
    );
    let out = at(&dir, "v.svg");
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .args(args)
            .output()
            .unwrap();
        (
            out.status.code().unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    };
    let refused = run(&["render", &file, "--lengths", "V", "-o", &out]);
    assert_eq!(refused.0, 6, "{}", refused.1);
    assert!(refused.1.contains("\"V\" is analog"), "{}", refused.1);
    assert_eq!(refused, run(&["edges", &file, "V"]));
    assert!(!std::path::Path::new(&out).exists());
    let fold = run(&[
        "render",
        &file,
        "--persistence",
        "eye",
        "--lengths",
        "V",
        "-o",
        &out,
    ]);
    assert_eq!(fold.0, 2, "{}", fold.1);
}
