//! `tickwave decode --list`.

use std::fs;
use std::path::Path;

mod common;

use common::{tickwave, uart, vcd};

/// 115200 baud, in ns a bit.
const BIT: u64 = 8681;

/// `tickwave decode` of `capture` with `args`: its output and its errors.
fn decode(capture: &str, args: &[&str]) -> (String, String) {
    let (ok, out, err) = tickwave(&[&["decode", capture][..], args].concat());
    assert!(ok, "{args:?}: {err}");
    (out, err)
}

/// Two UART lines that take turns, and a clock that runs between them.
fn turns(dir: &Path) -> String {
    let line = |texts: &[(&[u8], u64)]| {
        let edges = texts.iter().flat_map(|(text, at)| uart(text, *at, BIT));
        edges.collect::<Vec<u64>>()
    };
    let tx = line(&[(b"AT\r\n", 1_000_000), (b"AT+GMR\r\n", 5_000_000)]);
    let rx = line(&[(b"OK\r\n", 3_000_000), (b"v1.2\t", 7_000_000)]);
    let sck: Vec<u64> = (0..16).map(|k| 2_000_000 + 500 * k).collect();
    let channels = [("TX", true, tx), ("RX", true, rx), ("SCK", false, sck)];
    let path = dir.join("turns.vcd");
    fs::write(&path, vcd(&channels, 9_000_000)).unwrap();
    path.to_str().unwrap().to_owned()
}

/// A UART's list is its lines of text, those of two in the order of time, each naming its own; its
/// counts go to stderr as they went to the output without `--list`.
#[test]
fn text_is_listed_by_its_lines_in_the_order_of_time() {
    let dir = tempfile::tempdir().unwrap();
    let capture = turns(dir.path());
    let both = ["-d", "tx=uart:line=TX", "-d", "rx=uart:line=RX"];
    let (out, err) = decode(&capture, &[&both[..], &["--list"]].concat());
    assert_eq!(
        out,
        "1.000000 ms  tx  AT\\n\n\
         3.000000 ms  rx  OK\\n\n\
         5.000000 ms  tx  AT+GMR\\n\n\
         7.000000 ms  rx  v1.2\\t\n"
    );
    let (counts, _) = decode(&capture, &both);
    assert!(counts.contains("tx/byte: 12\n"), "{counts}");
    assert!(err.ends_with(&counts), "{err}");
    let (out, _) = decode(&capture, &["-d", "uart:line=TX", "--list"]);
    assert_eq!(out, "1.000000 ms  AT\\n\n5.000000 ms  AT+GMR\\n\n");
}

/// A line of text comes where it starts, though another analysis's line ends before it does.
#[test]
fn a_long_line_of_text_comes_where_it_starts() {
    let dir = tempfile::tempdir().unwrap();
    let long = uart(&[b'U'; 100], 1_000_000, BIT);
    let short = uart(b"OK\n", 2_000_000, BIT);
    let path = dir.path().join("long.vcd");
    let channels = [("TX", true, long), ("RX", true, short)];
    fs::write(&path, vcd(&channels, 20_000_000)).unwrap();
    let given = ["-d", "tx=uart:line=TX", "-d", "rx=uart:line=RX", "--list"];
    let (out, _) = decode(path.to_str().unwrap(), &given);
    let long = "U".repeat(100);
    assert_eq!(
        out,
        format!("1.000000 ms  tx  {long}\n2.000000 ms  rx  OK\\n\n")
    );
}

/// Items are listed by start, kind and label, a kind of each analysis's own where there are
/// several; and `--kinds` lists a text's items.
#[test]
fn items_are_listed_by_start_kind_and_label() {
    let dir = tempfile::tempdir().unwrap();
    let capture = turns(dir.path());
    let (out, _) = decode(
        &capture,
        &["-d", "uart:line=RX", "--list", "--kinds", "byte"],
    );
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 9, "{out}");
    assert_eq!(lines[0], "3.000000 ms  byte  0x4F 'O'");
    let (out, _) = decode(
        &capture,
        &["-d", "uart:line=RX", "-d", "clock:clock=SCK", "--list"],
    );
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].starts_with("2.000000 ms  clock/"), "{out}");
    assert_eq!(
        lines[lines.len() - 2..],
        ["3.000000 ms  uart  OK\\n", "7.000000 ms  uart  v1.2\\t"]
    );
}

/// A start is a time `--from` takes, to its last digit.
#[test]
fn a_start_can_be_given_back_as_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let capture = turns(dir.path());
    let list = |from: &[&str]| {
        let given = ["-d", "uart:line=TX", "--list", "--kinds", "byte"];
        decode(&capture, &[&given[..], from].concat()).0
    };
    let all = list(&[]);
    let second = all.lines().nth(5).unwrap();
    let from = second.split("  ").next().unwrap();
    assert_eq!(
        list(&["--from", from]).lines().next(),
        Some(second),
        "{all}"
    );
}
