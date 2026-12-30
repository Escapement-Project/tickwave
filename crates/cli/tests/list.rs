//! `tickwave decode --list`.

use std::fs;
use std::path::Path;

mod common;

use common::{polls, tickwave, uart, vcd};
use serde_json::Value;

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

/// An SPI bus, mode 0 at 1 MHz, with a transaction each millisecond that sends the first of a pair on MOSI
/// while the second comes on MISO.
fn spi(dir: &Path, transactions: &[[&[u8]; 2]]) -> String {
    let (mut sck, mut cs) = (vec![], vec![]);
    let mut lines = [(false, vec![]), (false, vec![])];
    for (sent, start) in transactions.iter().zip((1..).map(|k| k * 1_000_000)) {
        let bits = sent[0].len() as u64 * 8;
        sck.extend((0..2 * bits).map(|k| start + 500 * (k + 1)));
        cs.extend([start - 500, start + 1000 * bits + 500]);
        for ((level, edges), bytes) in lines.iter_mut().zip(sent) {
            for k in 0..bits {
                let next = bytes[k as usize / 8] >> (7 - k % 8) & 1 == 1;
                if next != *level {
                    edges.push(start + 1000 * k);
                    *level = next;
                }
            }
        }
    }
    let [(_, mosi), (_, miso)] = lines;
    let channels = [
        ("SCK", false, sck),
        ("CS", true, cs),
        ("MOSI", false, mosi),
        ("MISO", false, miso),
    ];
    let path = dir.join("spi.vcd");
    fs::write(&path, vcd(&channels, 9_000_000)).unwrap();
    path.to_str().unwrap().to_owned()
}

/// The bytes of a bus are parts of its transfers, whatever they say as text: its list has the
/// transfers, each with its bytes, those of two directions by their names, and what went wrong. The
/// kinds asked for by name have their items, as ever.
#[test]
fn a_bus_is_listed_by_its_transfers() {
    let dir = tempfile::tempdir().unwrap();
    let capture = spi(dir.path(), &[[b"AT+GMR\nAT\n", b"ok\nv1.2.3\n"]]);
    let (out, err) = decode(&capture, &["-d", "spi", "--list"]);
    assert_eq!(
        out,
        "999.500 µs  transaction  0x41, 10 bytes: mosi 41 54 2B 47 4D 52 0A 41 54 0A, \
         miso 6F 6B 0A 76 31 2E 32 2E 33 0A\n\
         999.500 µs  mode  Mode 0, measured\n"
    );
    assert!(err.contains("spi/mosi: 10\nspi/miso: 10\n"), "{err}");
    let (out, _) = decode(&capture, &["-d", "spi", "--list", "--kinds", "miso"]);
    assert!(out.starts_with("1.000000 ms  miso  0x6F\n"), "{out}");
    let (out, _) = decode(&capture, &["-d", "spi", "--list", "--kinds", "transaction"]);
    assert_eq!(out, "999.500 µs  transaction  0x41, 10 bytes\n");
}

/// Every transfer's row has the bytes that `--json` gives as its parts, sixteen of a kind at most, and
/// then how many more there are: as many as its label counts, so none that was cut short. A CAN frame's
/// label says them already.
#[test]
fn each_transfer_s_row_has_its_bytes() {
    let mut joined = 0;
    for (name, decoder, of, kinds) in [
        ("i2c", "i2c", "transfer", &["byte"][..]),
        ("spi", "spi", "transaction", &["mosi", "miso", "wide"]),
        ("can", "can:RX=CAN", "frame", &["byte"]),
    ] {
        let path = format!("../../testdata/decoders/{name}.tickwave");
        let (json, _) = decode(&path, &["-d", decoder, "--json"]);
        let items: Vec<Value> = json
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let (list, _) = decode(&path, &["-d", decoder, "--list"]);
        let mark = format!("  {of}  ");
        let field = if of == "frame" { "value" } else { "data" };
        let mut rows = list.lines().filter_map(|l| Some(l.split_once(&mark)?.1));
        for item in items.iter().filter(|i| i["kind"] == of) {
            let label = item["label"].as_str().unwrap().replace('\u{a0}', " ");
            let bytes = |kind: &&str| -> Vec<&str> {
                let parts = items
                    .iter()
                    .filter(|i| i["parent"] == item["citation"] && i["kind"] == *kind);
                let values = parts.filter_map(|i| i["fields"][field]["value"].as_str());
                values.map(|v| v.strip_prefix("0x").unwrap()).collect()
            };
            let each: Vec<Vec<&str>> = kinds.iter().map(bytes).collect();
            if let Some((count, _)) = label.rsplit_once(" byte") {
                let sent = each[0].len() + each.get(2).map_or(0, Vec::len);
                assert!(count.ends_with(&format!(" {sent}")), "{label}: {each:?}");
            }
            let said = kinds.iter().zip(&each).filter(|(_, b)| !b.is_empty());
            let said = said.map(|(kind, bytes)| {
                let (first, more) = bytes.split_at(bytes.len().min(16));
                let kind = if kinds.len() > 1 {
                    format!("{kind} ")
                } else {
                    String::new()
                };
                let more = if more.is_empty() {
                    String::new()
                } else {
                    format!(" and {} more", more.len())
                };
                format!("{kind}{}{more}", first.join(" "))
            });
            let said = said.collect::<Vec<_>>().join(", ");
            // An I2C transfer's label ends with the first of them, which its row has once.
            let label = match label.split_once(": 0x") {
                Some((before, _)) if of == "transfer" => before.to_owned(),
                _ => label,
            };
            let mut want =
                match said.is_empty() || label.ends_with(&format!(" {}", each[0].join(" "))) {
                    true => label,
                    false => format!("{label}: {said}"),
                };
            // What the next transfer's START says of this one.
            if item["fields"]["ended by"]["value"] == "repeated START" {
                want += ", then a repeated START";
                joined += 1;
            }
            // Rows that repeat are written once, and none here do.
            assert_eq!(rows.next(), Some(&*want), "{}", item["citation"]);
        }
        assert_eq!(rows.next(), None);
    }
    assert!(joined > 0);
}

/// How long after the end of all before it each starts, of items and of lines of text, or a - where
/// some of that hadn't ended.
#[test]
fn the_pauses_are_said_where_asked_for() {
    let path = "../../testdata/decoders/i2c.tickwave";
    // What wasn't answered lies within its transfer.
    let kinds = ["-d", "i2c", "--kinds", "transfer,no-answer"];
    let (json, _) = decode(path, &[&kinds[..], &["--json"]].concat());
    let (list, _) = decode(path, &[&kinds[..], &["--list", "--gaps"]].concat());
    let mut ended: Option<i64> = None;
    let mut rows = list.lines();
    let items = json
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap());
    let mut spans: Vec<[i64; 2]> = items
        .map(|i| ["start", "end"].map(|k| i[k].as_i64().unwrap()))
        .collect();
    // They are written as they end.
    spans.sort_by_key(|s| s[0]);
    for [start, end] in spans {
        let row = rows.next().unwrap();
        let said = row.split("  ").nth(1).unwrap();
        let ns = said.strip_prefix('+').map(|gap| {
            let (n, unit) = gap.split_once(' ').unwrap();
            let unit = ["ns", "µs", "ms"].iter().position(|u| *u == unit).unwrap();
            (n.parse::<f64>().unwrap() * 1000f64.powi(unit as i32)).round() as i64
        });
        let want = ended.map(|e| start - e).filter(|&gap| gap >= 0);
        assert_eq!(ns, want, "{row}");
        assert_eq!(said == "-", want.is_none(), "{row}");
        ended = ended.max(Some(end));
    }
    let dir = tempfile::tempdir().unwrap();
    let both = ["-d", "tx=uart:line=TX", "-d", "rx=uart:line=RX"];
    let (out, _) = decode(
        &turns(dir.path()),
        &[&both[..], &["--list", "--gaps"]].concat(),
    );
    // Each to the end of its last stop bit: four bytes of 10 bits, then eight.
    assert_eq!(
        out,
        "1.000000 ms  -  tx  AT\\n\n\
         3.000000 ms  +1.652765 ms  rx  OK\\n\n\
         5.000000 ms  +1.652765 ms  tx  AT+GMR\\n\n\
         7.000000 ms  +1.305525 ms  rx  v1.2\\t\n"
    );
}

/// A message's block, whose bytes are one item, two where it's written and read.
#[test]
fn a_message_s_row_has_the_bytes_of_its_blocks() {
    let path = "../../testdata/decoders/smbus.tickwave";
    let (out, _) = decode(path, &["-d", "i2c", "-d", "smbus", "--list"]);
    for row in [
        "i2c/transfer  Write 0x0B, 1 byte: 20, then a repeated START\n",
        "smbus/message  Block Read 0x0B, command 0x20: 8 bytes: 74 69 63 6B 77 61 76 65\n",
        "command 0x0A: 2 bytes written, 1 byte read: 41 42 E9\n",
        // Its label has the value.
        "smbus/message  Read Word 0x0B, command 0x0D: 0x005F\n",
    ] {
        assert!(out.contains(row), "{row}: {out}");
    }
}

/// A row has all of its transfer's bytes, though the span asked for begins in the midst of them.
#[test]
fn a_span_doesn_t_cut_a_transfer_s_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let capture = spi(dir.path(), &[[b"AT+GMR\nAT\n", b"ok\nv1.2.3\n"]]);
    let span = ["-d", "spi", "--list", "--from", "1.03ms", "--to", "1.04ms"];
    let (out, _) = decode(&capture, &span);
    assert!(
        out.contains(": mosi 41 54 2B 47 4D 52 0A 41 54 0A, miso 6F"),
        "{out}"
    );
}

/// Transfers that are alike in their bytes too are written once, and those that differ in one aren't.
#[test]
fn rows_that_differ_in_a_byte_are_not_written_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let list = |last| {
        let sent = [b"\x05\x01", b"\x05\x01", b"\x05\x01", last].map(|b: &[u8; 2]| [&b[..]; 2]);
        let (out, _) = decode(&spi(dir.path(), &sent), &["-d", "spi", "--list"]);
        let rows = out.lines().filter(|l| l.contains("  transaction  "));
        (rows.count(), out)
    };
    let (rows, out) = list(b"\x05\x01");
    assert!(rows == 2 && out.contains("times more"), "{out}");
    let (_, out) = list(b"\x05\x81");
    assert!(
        out.contains("ms  transaction  0x05, 2 bytes: mosi 05 81, miso 05 81\n"),
        "{out}"
    );
}

/// `*` is what no `--kinds` is, and `i2c/*` each kind of it by its name, the bytes too.
#[test]
fn a_star_lists_as_no_kinds_do_and_an_analysis_s_star_every_kind() {
    let path = "../../testdata/decoders/i2c.tickwave";
    let list = |kinds: &[&str]| decode(path, &[&["-d", "i2c", "--list"], kinds].concat()).0;
    assert_eq!(list(&["--kinds", "*"]), list(&[]));
    let every = list(&["--kinds", "i2c/*"]);
    for kind in ["transfer", "address", "byte", "no-answer"] {
        assert!(every.contains(&format!("  {kind}  ")), "{kind}: {every}");
    }
}

/// The kinds each fixture's list has, as `analysis/kind`, and that none of its rows is a string of
/// bytes that say nothing.
#[test]
fn what_a_list_leaves_out_is_the_bytes_and_what_lies_beside_them() {
    let recipe = "../../web/fixtures/jtag-dap.recipe.toml";
    for (fixture, given, has, not) in [
        (
            "i2c",
            ["-d", "i2c", "-d", "clock:clock=SCL"],
            &["i2c/transfer", "i2c/no-answer", "i2c/refused", "i2c/held"][..],
            &["i2c/address", "i2c/byte"][..],
        ),
        (
            "can",
            ["-d", "can:RX=CAN", "-d", "clock:clock=CAN"],
            &["can/frame", "can/fault", "can/error-flag", "can/overload"],
            &["can/byte"],
        ),
        (
            "smbus",
            ["-d", "i2c", "-d", "smbus"],
            &[
                "i2c/transfer",
                "smbus/message",
                "smbus/wrong-pec",
                "smbus/timeout",
            ],
            &["i2c/byte", "smbus/command", "smbus/block", "smbus/data"],
        ),
        // A read of memory is part of nothing, but it reads another's items.
        (
            "jtag-dap",
            ["--recipe", recipe, "--from", "0"],
            &["jtag/dr-scan", "jtag/data", "adi/dp-write", "mem/mem-read"],
            &[],
        ),
    ] {
        let path = format!("../../testdata/decoders/{fixture}.tickwave");
        let (out, err) = decode(&path, &[&given[..], &["--list"]].concat());
        let listed: Vec<&str> = out.lines().filter_map(|l| l.split("  ").nth(1)).collect();
        for kind in has {
            assert!(listed.contains(kind), "{fixture}: {kind} in {out}");
        }
        for kind in not {
            assert!(!listed.contains(kind), "{fixture}: {kind} in {out}");
            assert!(err.contains(&format!("{kind}: ")), "{fixture}: {err}");
        }
        assert!(
            !out.contains("\\x") && !out.contains("\u{b7}"),
            "{fixture}: {out}"
        );
    }
}

/// A line with many bytes that aren't text gives them in hex, all of them; one with a few stays text.
#[test]
fn a_line_that_is_hardly_text_is_given_in_hex() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mixed.vcd");
    let sent: [&[u8]; 3] = [b"\x00\xffboot\r\n", b"\x01\x83\x02AB\r\n", b"\x02AT\x03\n"];
    let edges = |at| {
        let lines = sent.iter().zip([1_000_000u64, 3_000_000, 5_000_000]);
        lines
            .flat_map(move |(bytes, t)| uart(bytes, t + at, BIT))
            .collect()
    };
    let channels = [("TX", true, edges(0)), ("RX", true, edges(1_000_000))];
    fs::write(&path, vcd(&channels, 9_000_000)).unwrap();
    let path = path.to_str().unwrap();
    let (out, _) = decode(path, &["-d", "uart:line=TX", "--list"]);
    assert_eq!(
        out,
        "1.000000 ms  \\x00\\xffboot\\n\n\
         3.000000 ms  byte  01 83 02 41 42 0D 0A\n\
         5.000000 ms  \\x02AT\\x03\\n\n"
    );
    let both = ["-d", "tx=uart:line=TX", "-d", "rx=uart:line=RX", "--list"];
    let (out, _) = decode(path, &both);
    assert!(
        out.contains("  tx/byte  01 83 02 41 42 0D 0A\n4.000000 ms  rx/byte  01 83"),
        "{out}"
    );
}

/// A long line is cut, and each part has its own bytes. A carriage return that ends one is only known to
/// be its last once the next part has begun.
#[test]
fn a_cut_line_in_hex_has_its_own_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cut.vcd");
    let sent = [&[1; 29][..], b"\t\r", &[2; 3], b"\n"].concat();
    fs::write(
        &path,
        vcd(&[("TX", true, uart(&sent, 1_000_000, BIT))], 9_000_000),
    )
    .unwrap();
    let (out, _) = decode(path.to_str().unwrap(), &["-d", "uart:line=TX", "--list"]);
    let bytes: Vec<_> = out
        .lines()
        .map(|l| l.split("  byte  ").nth(1).unwrap())
        .collect();
    assert_eq!(
        bytes,
        [&*format!("{}09 0D", "01 ".repeat(29)), "02 02 02 0A"]
    );
}

/// A byte that isn't known has its place among those that are.
#[test]
fn a_byte_that_is_not_known_has_its_place_in_hex() {
    let path = "../../testdata/decoders/uart.tickwave";
    let (out, _) = decode(path, &["-d", "uart:line=TX", "--list"]);
    assert!(out.ends_with("ms  byte  E9 FF ??\n"), "{out}");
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

/// What repeats is written once, from the transfer it starts with, and counted.
#[test]
fn what_repeats_is_written_once() {
    let dir = tempfile::tempdir().unwrap();
    // The first ends as those after it do.
    let [read, write] = [0x51 << 1 | 1, 0x51 << 1];
    let asked = [&[read][..], &[write; 40], &[read]].concat();
    let capture = dir.path().join("polls.vcd");
    fs::write(&capture, polls(&asked)).unwrap();
    let capture = capture.to_str().unwrap();
    let kinds = ["--kinds", "transfer,address,no-answer"];
    let (out, err) = decode(capture, &[&["-d", "i2c", "--list"], &kinds[..]].concat());
    assert_eq!(
        out,
        "1.000000 ms  transfer  Read 0x51, 0 bytes\n\
         1.005000 ms  address  Read 0x51, NACK\n\
         1.005000 ms  no-answer  No answer from 0x51\n\
         2.000000 ms  transfer  Write 0x51, 0 bytes\n\
         2.005000 ms  address  Write 0x51, NACK\n\
         2.005000 ms  no-answer  No answer from 0x51\n\
         # the 3 lines above come 39 times more, the last from 41.000000 ms\n\
         42.000000 ms  transfer  Read 0x51, 0 bytes\n\
         42.005000 ms  address  Read 0x51, NACK\n\
         42.005000 ms  no-answer  No answer from 0x51\n"
    );
    assert!(err.contains("i2c/no-answer: 42\n"), "{err}");
    let (out, _) = decode(capture, &[&["-d", "i2c", "--json"], &kinds[..]].concat());
    assert_eq!(out.lines().count(), 3 * 42);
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
