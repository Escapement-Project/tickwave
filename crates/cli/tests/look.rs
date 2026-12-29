//! `tickwave look`: what it says of a capture, and what it stays silent on.

mod common;
#[path = "common/look.rs"]
mod shared;

use std::path::Path;
use std::process::Command;

use common::{tickwave, uart, vcd};
use serde_json::{Value, json};
use shared::{Wire, answer, at, draw, drawn, dump, i2c, line, said};
use tempfile::TempDir;

const ENERGY: &str = "../../web/fixtures/energy.tickwave";
const SWD: &str = "../../testdata/decoders/swd-wait-runs.tickwave";
const CAN: &str = "../../testdata/decoders/can.tickwave";
const SMBUS: &str = "../../testdata/decoders/smbus.tickwave";
const TEXT: &[u8] = b"boot: clocks up, 3 sensors found. Temperature 21.5, battery 3.92 V\r\n";

/// The decoders of the protocols `file` reads as, with the arguments `args`.
fn reads_as(args: &[&str]) -> Vec<String> {
    let answer = answer(args);
    let read = answer["reads_as"].as_array().unwrap().iter();
    let specs = read.flat_map(|r| {
        let others = r["or_recipes"].as_array().unwrap().iter();
        std::iter::once(&r["recipe"]).chain(others)
    });
    specs.map(|s| s.as_str().unwrap().to_owned()).collect()
}

/// SWD's two lines at 1 MHz: from `t` on, a line reset, then each transfer, a read of the request, the
/// acknowledge and the data given. `None` for one that nobody answers. `wrong` gives the last one a wrong
/// parity bit.
fn poll(lines: &mut [Wire; 2], mut t: u64, transfers: &[(u8, Option<(u8, u32)>)], wrong: bool) {
    let mut bits = [vec![true; 52], vec![false; 4]].concat();
    for (k, (request, answer)) in transfers.iter().enumerate() {
        bits.extend((0..8).map(|b| request >> b & 1 == 1));
        bits.push(true);
        let (ack, data) = answer.unwrap_or((0b111, u32::MAX));
        bits.extend((0..3).map(|b| ack >> b & 1 == 1));
        bits.extend((0..32).map(|b| data >> b & 1 == 1));
        let wrong = wrong && k + 1 == transfers.len();
        let parity = (data.count_ones() % 2 == 1) != wrong;
        bits.push(parity || answer.is_none());
        bits.extend([true, false, false, false, false]);
    }
    let [clock, data] = lines;
    for bit in bits {
        data.set(t, bit);
        clock.set(t + 500, true);
        clock.set(t + 1000, false);
        t += 1000;
    }
}

fn swd(transfers: &[(u8, Option<(u8, u32)>)], wrong: bool) -> [Wire; 2] {
    let mut lines = [Wire::new(false), Wire::new(true)];
    poll(&mut lines, 100_000, transfers, wrong);
    lines
}

const READS: [(u8, Option<(u8, u32)>); 5] = [
    (0xA5, Some((1, 0x2BA0_1477))),
    (0x8D, Some((1, 0xF000_0040))),
    (0x9F, Some((1, 0x2477_0011))),
    (0xBD, Some((1, 0x410C_C601))),
    (0xBD, Some((1, 0x0000_0007))),
];

fn pair(dir: &TempDir, names: [&str; 2], [a, b]: [Wire; 2], starts: [bool; 2]) -> String {
    dump(
        dir,
        &[
            (names[0], starts[0], a.edges),
            (names[1], starts[1], b.edges),
        ],
    )
}

/// A serial line, idle high, that sends each frame's bits after a start bit and before a stop bit.
fn serial(frames: impl Iterator<Item = Vec<bool>>, bit: u64) -> Vec<u64> {
    let (mut line, mut t) = (Wire::new(true), 1_000_000);
    for frame in frames {
        for level in [vec![false], frame, vec![true]].concat() {
            line.set(t, level);
            t += bit;
        }
    }
    line.edges
}

/// `byte`'s lowest `bits`, and a bit that makes the count of ones even.
fn even(byte: u8, bits: u8) -> Vec<bool> {
    let mut frame: Vec<bool> = (0..bits).map(|b| byte >> b & 1 == 1).collect();
    frame.push(frame.iter().filter(|&&b| b).count() % 2 == 1);
    frame
}

/// Bursts of a clock whose pulses last `half`, as a drawn capture has them.
fn clocked(half: u64) -> Value {
    json!([20, [20, half, half], half, {"any": [3000, 9000]}])
}

/// The times of a channel's edges.
fn times(file: &str, channel: &str) -> Vec<u64> {
    let (_, dump, _) = tickwave(&["export", file, "--channel", channel]);
    let times = dump
        .lines()
        .filter_map(|l| l.strip_prefix('#')?.parse().ok());
    let mut times: Vec<u64> = times.skip(1).collect();
    // The last is the dump's end.
    times.pop();
    times
}

/// A wire's edges as a channel of a drawn capture has them.
fn drawing(starts: &str, edges: &[u64]) -> Value {
    let lengths: Vec<u64> = edges.windows(2).map(|w| w[1] - w[0]).collect();
    json!({"starts": starts, "from": edges[0], "wave": lengths})
}

/// A log that a relay's edges put spikes on, and a line that toggles all the while: a serial line, whose
/// 16 bursts each have a relay's edge in every other one.
fn relay(dir: &TempDir) -> String {
    let (mut log, mut relay) = (Vec::new(), Vec::new());
    for k in 0..16u64 {
        let begins = 1_000_000 + 9_000_000 * k;
        let edges = uart(TEXT, begins, 8681);
        if k % 2 == 1 {
            // In the middle of a level long enough to hold it.
            let mut place = edges.windows(2).skip(40 + k as usize);
            let place = place.find(|w| w[1] - w[0] > 30_000).unwrap()[0] + 12_000;
            relay.push(place - 700);
            log.extend([place, place + 300]);
        }
        log.extend(edges);
    }
    log.sort_unstable();
    let last = *log.last().unwrap();
    let pwm = (3000..last).step_by(41_037).collect();
    dump(
        dir,
        &[
            ("LOG", true, log),
            ("K1", false, relay),
            ("PWM", false, pwm),
        ],
    )
}

// ---- Whole answers ----

/// The answers in testdata/look/answers/, word for word. `TICKWAVE_EXPECTED=overwrite` writes them again.
#[test]
fn whole_answers() {
    let dir = tempfile::tempdir().unwrap();
    let relay = relay(&dir);
    let answers = [
        ("energy", vec![ENERGY]),
        ("swd-wait-runs", vec![SWD]),
        ("smbus-sda", vec![SMBUS, "SDA"]),
        ("relay", vec![relay.as_str()]),
    ];
    for (name, args) in answers {
        let said = said(&args).replace(dir.path().to_str().unwrap(), "DIR");
        let path = Path::new("../../testdata/look/answers").join(format!("{name}.txt"));
        if std::env::var("TICKWAVE_EXPECTED").is_ok_and(|v| v == "overwrite") {
            std::fs::write(&path, &said).unwrap();
        }
        let expected = std::fs::read_to_string(&path).unwrap_or_default();
        assert_eq!(said, expected, "{path:?}");
    }
}

/// Captures with nothing wrong in them, those the rules are held to too.
#[test]
fn a_healthy_capture_has_nothing_unlike_the_rest_and_no_protocol() {
    let text = std::fs::read_to_string("../../testdata/look/healthy.json").unwrap();
    let healthy: Value = serde_json::from_str(&text).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for test in drawn::list(&healthy["tests"]) {
        let file = draw(&dir, test["channels"].clone());
        let answer = answer(&[&file]);
        for key in ["unlike", "reads_as"] {
            if answer[key] != json!([]) {
                wrong.push(format!("{}: {key} {}", test["name"], answer[key]));
            }
        }
        let text = said(&[&file]);
        assert!(line(&text, "Nothing here stands out").is_some(), "{text}");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---- Each protocol where it is, and where something like it is ----

#[test]
fn swd_is_read_where_transfers_are_answered() {
    let dir = tempfile::tempdir().unwrap();
    let names = ["CLK", "DIO"];
    let read = |wires| reads_as(&[&pair(&dir, names, wires, [false, true])]);
    assert_eq!(
        read(swd(&READS, false)),
        ["swd:swclk=top.CLK,swdio=top.DIO"]
    );
    let silent = [
        ("a wrong parity", swd(&READS, true)),
        ("three transfers", swd(&READS[..3], false)),
        ("one over and over", swd(&[READS[0]; 20], false)),
        ("nobody answers", swd(&[(0xA5, None); 20], false)),
        (
            "no acknowledge there is",
            swd(&[&READS[..], &[(0xA5, Some((0b101, 0)))]].concat(), false),
        ),
        ("changes with no clock", {
            let [clock, mut data] = swd(&READS, false);
            let last = clock.edges[clock.edges.len() - 1];
            (1..200).for_each(|k| data.set(last + 700 * k, k % 2 == 1));
            [clock, data]
        }),
    ];
    for (what, wires) in silent {
        assert_eq!(read(wires), [""; 0], "{what}");
    }
}

/// Polls that nobody answers prove nothing, but beside those that are answered they are told.
#[test]
fn swd_tells_who_answers_and_when() {
    let dir = tempfile::tempdir().unwrap();
    let mut lines = [Wire::new(false), Wire::new(true)];
    let answered = [READS, READS].concat();
    for k in 0..60 {
        let transfers = if k == 40 {
            &answered[..]
        } else {
            &[(0xA5, None)]
        };
        poll(&mut lines, 100_000 + 2_000_000 * k, transfers, false);
    }
    let file = pair(&dir, ["CLK", "DIO"], lines, [false, true]);
    let read = &answer(&[&file])["reads_as"][0]["read"];
    let answered = |k: usize| {
        let n = |key: &str| read[k][key].as_u64().unwrap();
        n("transfers") - n("unanswered")
    };
    assert_eq!((answered(0), answered(1)), (10, 0), "{read}");
    assert!(read[1]["transfers"].as_u64().unwrap() >= 10, "{read}");
    let text = said(&[&file]);
    let read = "  SWD, top.CLK as swclk and top.DIO as swdio: 38 transfers from 80.07 ms to 109 ms, one \
                of the stretches that were tried, 28 not answered, none with a decoding error\n    \
                and 38 transfers from 0 ms to 37 ms, none answered\n";
    assert!(text.contains(read), "{text}");
}

/// A line that isn't a UART's until its second burst.
#[test]
fn a_stretch_that_reads_as_nothing_was_tried_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut line: Vec<u64> = (0..6000u64)
        .map(|k| 1_000_000 + 8681 * (6 * (k / 2) + 5 * (k % 2)))
        .collect();
    for k in 0..4 {
        line.extend(uart(TEXT, 700_000_000 + 60_000_000 * k, 8681));
    }
    let file = dump(&dir, &[("L", true, line)]);
    let text = said(&[&file]);
    let read = "  UART, top.L: 272 bytes from 680 ms to 886.894399 ms, one of the stretches that were \
                tried, none with a decoding error, at 115,200 baud by its pulses\n    \
                but not as UART from 0 ms to 107.64 ms\n";
    assert!(text.contains(read), "{text}");
}

#[test]
fn i2c_is_read_where_the_clock_has_nine_pulses_a_byte() {
    let dir = tempfile::tempdir().unwrap();
    let read = |wires| reads_as(&[&pair(&dir, ["C", "D"], wires, [true, true])]);
    let write: &[(u8, bool)] = &[(0xA0, true), (0x10, true), (0x5A, true)];
    let nobody: &[(u8, bool)] = &[(0xB4, false)];
    let good = [write; 4];
    assert_eq!(read(i2c(&[write, write])), ["i2c:scl=top.C,sda=top.D"]);
    assert_eq!(read(i2c(&[nobody; 3])), ["i2c:scl=top.C,sda=top.D"]);
    // A clock that idles high under a select line: a START, nine bytes of nothing, a STOP.
    let select = || {
        let (mut clock, mut select) = (Wire::new(true), Wire::new(true));
        for k in 0..12 {
            let mut t = 1_000_000 + 1_000_000 * k;
            select.set(t, false);
            for _ in 0..36 {
                clock.set(t + 5000, false);
                clock.set(t + 10_000, true);
                t += 10_000;
            }
            select.set(t + 5000, true);
        }
        [clock, select]
    };
    assert_eq!(read(select()), [""; 0], "a select line");
    // The data line changes 40 times before the clock's first pulse.
    let [mut clock, mut data] = i2c(&good);
    clock.edges.insert(0, 90_000);
    let before = (0..40).map(|k| 1000 + 2000 * k);
    data.edges = before.chain(data.edges).collect();
    let file = pair(&dir, ["C", "D"], [clock, data], [false, true]);
    assert_eq!(reads_as(&[&file]), [""; 0], "changes of no message");
    // Eight clocks in the last byte.
    let [mut clock, data] = i2c(&good);
    let cut = clock.edges.len() - 3;
    clock.edges.drain(cut..cut + 2);
    assert_eq!(read([clock, data]), [""; 0], "a byte cut short");

    let empty: &[(u8, bool)] = &[];
    assert_eq!(
        read(i2c(&[write, write, empty, write, write])),
        [""; 0],
        "a message of nothing"
    );
    // The clock runs on after the last.
    let [mut clock, data] = i2c(&good);
    let last = *data.edges.last().unwrap();
    (1..80).for_each(|k| clock.set(last + 5000 * k, k % 2 == 0));
    assert_eq!(read([clock, data]), [""; 0], "clocks of no message");
}

#[test]
fn a_uart_is_read_with_the_settings_that_read_it() {
    let dir = tempfile::tempdir().unwrap();
    let read = |starts, edges| reads_as(&[&dump(&dir, &[("L", starts, edges)])]);
    let plain = |b: &u8| (0..8).map(|k| b >> k & 1 == 1).collect::<Vec<bool>>();
    let text = || TEXT.iter();
    let sent = |bit| serial(text().map(plain), bit);
    assert_eq!(read(true, sent(8681)), ["uart:line=top.L,baud=115200"]);
    assert_eq!(
        read(false, sent(8681)),
        ["uart:line=top.L,baud=115200,inverted=on"]
    );
    // No usual rate.
    assert_eq!(read(true, sent(10_000)), ["uart:line=top.L,baud=100000"]);
    let parity = serial(text().map(|b| even(*b, 8)), 8681);
    assert_eq!(
        read(true, parity),
        ["uart:line=top.L,baud=115200,parity=even"]
    );
    // Seven bits and a parity bit are eight bits too, and both are said.
    let seven = serial(text().map(|b| even(*b, 7)), 8681);
    let both = [
        "uart:line=top.L,baud=115200",
        "uart:line=top.L,baud=115200,data=7,parity=even",
    ];
    assert_eq!(read(true, seven), both);
    // A rate near a usual one is given as that, and the line's own beside it.
    let file = dump(&dir, &[("L", true, sent(8500))]);
    assert_eq!(reads_as(&[&file]), ["uart:line=top.L,baud=115200"]);
    let text = said(&[&file]);
    assert!(
        line(&text, "at 117,600 baud by its pulses").is_some(),
        "{text}"
    );
}

#[test]
fn a_line_that_is_no_uart_is_not_read_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let plain = |b: &u8| (0..8).map(|k| b >> k & 1 == 1).collect::<Vec<bool>>();
    let sent = |bytes: &[u8]| serial(bytes.iter().map(plain), 8681);
    let mut few: Vec<Vec<bool>> = TEXT[..30].iter().map(plain).collect();
    few[20].extend([false, true]);
    // Bits that are mostly high, with a rest after each 200: few of the stop bits are low by chance.
    let mut x = 1u32;
    let bits = (0..20_000).map(|k| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        k % 230 >= 200 || x % 10 > 0
    });
    let mut mostly_high = Wire::new(true);
    (1_000_000..)
        .step_by(8681)
        .zip(bits)
        .for_each(|(t, bit)| mostly_high.set(t, bit));
    // Every third byte has a low stop bit.
    let long = TEXT.repeat(8);
    let thirds = long.iter().enumerate().map(|(k, b)| {
        let more = if k % 3 == 0 { &[false, true][..] } else { &[] };
        [&plain(b), more].concat()
    });
    let thirds: Vec<Vec<bool>> = thirds.collect();
    // Bytes of eight clock pulses, with a pause of three between.
    let mut clock = Wire::new(false);
    let mut t = 1_000_000;
    for _ in 0..40 {
        for _ in 0..8 {
            clock.set(t, true);
            clock.set(t + 1000, false);
            t += 2000;
        }
        t += 3000;
    }
    let lines = [
        ("mostly high", true, mostly_high.edges),
        ("wrong too often", true, serial(thirds.into_iter(), 8681)),
        ("fifteen bytes", true, sent(&TEXT[..15])),
        ("a wrong one of thirty", true, serial(few.into_iter(), 8681)),
        (
            "four bytes over and over",
            true,
            sent(&b"\x10\x8e3\x0f".repeat(20)),
        ),
        ("a clock", false, clock.edges),
        (
            "a square wave",
            true,
            (100..500).map(|k| k * 8681).collect(),
        ),
    ];
    for (what, starts, edges) in lines {
        let read = reads_as(&[&dump(&dir, &[("L", starts, edges)])]);
        assert_eq!(read, [""; 0], "{what}");
    }
}

/// How many errors are in what `file` first reads as, where it reads as `recipe`.
fn errors(file: &str, recipe: &str) -> Value {
    let told = answer(&[file]);
    let read = &told["reads_as"][0];
    assert_eq!(read["recipe"], recipe, "{read}");
    read["read"][0]["errors"].clone()
}

/// A line with a fault is the one somebody looks at. It's read where so much of it is right that it can't
/// be by chance, and how much is wrong is said.
#[test]
fn a_bus_with_a_fault_is_read_and_says_how_much_is_wrong() {
    let dir = tempfile::tempdir().unwrap();
    let plain = |b: &u8| (0..8).map(|k| b >> k & 1 == 1).collect::<Vec<bool>>();
    let mut frames: Vec<Vec<bool>> = TEXT.iter().map(plain).collect();
    frames[30].extend([false, true]);
    let file = dump(&dir, &[("L", true, serial(frames.into_iter(), 8681))]);
    assert_eq!(errors(&file, "uart:line=top.L,baud=115200"), 1);
    let text = said(&[&file]);
    let says = line(&text, "UART, top.L").unwrap();
    assert!(
        says.contains(" bytes throughout, 1 decoding error, at 115,2"),
        "{says}"
    );
    assert!(!text.contains("but not as"), "{text}");

    // Eight clocks in the last byte of twenty messages.
    let write: &[(u8, bool)] = &[(0xA0, true), (0x10, true), (0x5A, true)];
    let [mut clock, data] = i2c(&[write; 20]);
    let cut = clock.edges.len() - 3;
    clock.edges.drain(cut..cut + 2);
    let file = pair(&dir, ["C", "D"], [clock, data], [true, true]);
    assert_eq!(errors(&file, "i2c:scl=top.C,sda=top.D"), 1);

    let file = pair(&dir, ["C", "D"], swd(&READS.repeat(8), true), [false, true]);
    assert_eq!(errors(&file, "swd:swclk=top.C,swdio=top.D"), 1);

    // An error flag, what it breaks off, and a frame cut short.
    let spec = "can:rx=CAN,bitrate=500000,data_bitrate=2000000";
    assert_eq!(errors(CAN, spec), 3);

    // Without a parity bit there is less to be wrong. The line has one, and says so among the others.
    let read = reads_as(&["../../testdata/decoders/uart.tickwave"]);
    let rx = "uart:line=RX,baud=57600";
    let of_rx: Vec<_> = read.iter().filter(|r| r.starts_with(rx)).collect();
    let seven = format!("{rx},data=7,parity=odd,inverted=on");
    assert!(of_rx.len() > 1 && of_rx.contains(&&seven), "{of_rx:?}");
}

/// A log that floods the wire, captured from the midst of a byte on. It's read from where a byte is found.
#[test]
fn a_line_that_never_rests_is_read_from_its_first_whole_byte() {
    let dir = tempfile::tempdir().unwrap();
    let scattered = |k: u32| (k.wrapping_mul(0x9E37_79B9) >> 21) as u8;
    let plain = |b: u8| (0..8).map(|k| b >> k & 1 == 1).collect::<Vec<bool>>();
    // From `bits` after the first start bit on, which is no edge's place.
    let from = |edges: &[u64], bits: u64| {
        let cut = edges[0] + bits * 8681 + 3000;
        let before = edges.iter().filter(|t| **t < cut).count();
        let left = edges[before..].iter().map(|t| t - cut).collect();
        dump(&dir, &[("L", before % 2 == 0, left)])
    };
    let frames = || (0..400).map(|k| plain(scattered(k)));
    let flood = serial(frames(), 8681);
    for bits in 0..60 {
        let told = answer(&[&from(&flood, bits)]);
        let read = &told["reads_as"][0];
        assert_eq!(read["recipe"], "uart:line=top.L,baud=115200", "{bits}");
        let [start, _] = [0, 1].map(|i| read["read"][0]["span"][i].as_u64().unwrap());
        // On a start bit, within twenty bytes, and every byte from there on.
        let at = start + bits * 8681 + 3000;
        assert!(at % 86_810 < 2 && at < 21 * 86_810, "{bits}: from {start}");
        let bytes = read["read"][0]["bytes"].as_u64().unwrap();
        assert!(bytes + at / 86_810 >= 399, "{bits}: {bytes} bytes");
    }
    // A line that only has a UART's lengths.
    let lengths = (0..2000).scan(1_000_000, |t, k| {
        *t += (u64::from(scattered(k)) % 5 + 1) * 8681;
        Some(*t)
    });
    let edges: Vec<u64> = lengths.collect();
    assert_eq!(reads_as(&[&from(&edges, 4)]), [""; 0]);
}

#[test]
fn can_is_read_where_every_frame_is_whole() {
    let clean = [CAN, "--window", "2400us..3500us"];
    let spec = "can:rx=CAN,bitrate=500000,data_bitrate=2000000";
    assert_eq!(reads_as(&clean), [spec]);
    let told = answer(&clean);
    assert_eq!(told["reads_as"][0]["read"][0]["frames"], 8);
    // The pulses its change of rate falls in are of neither rate.
    assert_eq!(told["unlike"], json!([]));
    // One bit is wrong.
    let dir = tempfile::tempdir().unwrap();
    let mut edges = times(CAN, "CAN");
    edges.retain(|t| (2_400_000..3_500_000).contains(t));
    // From the fourth edge of a frame on: what's left of it is in no frame.
    let begins = edges[3] - 1000;
    let within = edges[3..].iter().map(|t| t - begins).collect();
    edges[11] += 2000;
    for (what, starts, edges) in [
        ("a wrong bit", true, edges),
        ("part of a frame first", false, within),
    ] {
        let file = dump(&dir, &[("CAN", starts, edges)]);
        assert_eq!(reads_as(&[&file]), [""; 0], "{what}");
    }
    // Two frames are too few.
    let few = "2400us..2650us";
    let text = said(&[CAN, "--window", few]);
    assert!(line(&text, "CAN, CAN").is_none(), "{text}");
}

/// A bus with no room left has eleven bits between two frames, and may be captured from the midst of one.
#[test]
fn a_full_bus_is_read_from_its_first_whole_frame() {
    let spec = "can:rx=CAN,bitrate=500000,data_bitrate=2000000";
    let (_, frames, _) = tickwave(&["decode", CAN, "-d", spec, "--kinds", "frame", "--json"]);
    // Those without the faster bits of CAN FD.
    let frames: Vec<Value> = (frames.lines().filter(|l| l.contains("\"0x30")))
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let edges = times(CAN, "CAN");
    let mut line: Vec<u64> = vec![0];
    for frame in &frames {
        let [start, end] = ["start", "end"].map(|k| frame[k].as_u64().unwrap());
        let next = line[line.len() - 1] + 22_000;
        let within = edges.iter().filter(|t| (start..end).contains(t));
        line.extend(within.map(|t| next + t - start));
    }
    let dir = tempfile::tempdir().unwrap();
    for skipped in [2, 5, 10] {
        let left = line[skipped..].iter().map(|t| t - line[skipped] + 900);
        let file = dump(&dir, &[("CAN", skipped % 2 == 1, left.collect())]);
        let told = answer(&[&file]);
        let read = &told["reads_as"][0];
        assert_eq!(read["recipe"], "can:rx=top.CAN,bitrate=500000", "{skipped}");
        let whole = read["read"][0]["frames"].as_u64();
        assert_eq!(whole, Some(frames.len() as u64 - 1), "{skipped}");
        // The frame it begins in isn't in the reading.
        let second = line.windows(2).filter(|w| w[1] - w[0] == 22_000).nth(1);
        let begins = second.unwrap()[1] - line[skipped] + 900;
        assert_eq!(read["read"][0]["span"][0], begins, "{skipped}");
    }
}

/// The recording's end cuts off what is on the bus then, and that is no fault in it.
#[test]
fn a_recording_may_end_in_the_middle_of_something() {
    let dir = tempfile::tempdir().unwrap();
    let write: &[(u8, bool)] = &[(0xA0, true), (0x10, true), (0x5A, true)];
    let [scl, sda] = i2c(&[write; 3]);
    let [swclk, swdio] = swd(&READS, false);
    let mut can = times(CAN, "CAN");
    can.retain(|t| (2_400_000..3_500_000).contains(t));
    let captures = [
        (
            vec![("A", true, scl.edges), ("B", true, sda.edges)],
            "i2c:scl=top.A,sda=top.B",
        ),
        (
            vec![("A", false, swclk.edges), ("B", true, swdio.edges)],
            "swd:swclk=top.A,swdio=top.B",
        ),
        (
            vec![("A", true, uart(TEXT, 1_000_000, 8681))],
            "uart:line=top.A,baud=115200",
        ),
        (
            vec![("A", true, can)],
            "can:rx=top.A,bitrate=500000,data_bitrate=2000000",
        ),
    ];
    for (mut channels, spec) in captures {
        let end = channels[0].2[channels[0].2.len() - 15];
        channels.iter_mut().for_each(|c| c.2.retain(|&t| t < end));
        let path = at(&dir, "cut.vcd");
        std::fs::write(&path, vcd(&channels, end)).unwrap();
        assert_eq!(reads_as(&[&path]), [spec]);
    }
    // It ends 2 us after a START, before that transfer has an address.
    let messages = |n| {
        let [scl, sda] = i2c(&vec![write; n]);
        [("A", true, scl.edges), ("B", true, sda.edges)]
    };
    let (mut channels, next) = (messages(5), messages(6));
    let start = next[1].2[channels[1].2.len()];
    channels[1].2.push(start);
    let path = at(&dir, "begun.vcd");
    std::fs::write(&path, vcd(&channels, start + 2000)).unwrap();
    assert_eq!(reads_as(&[&path]), ["i2c:scl=top.A,sda=top.B"]);
}

/// The fixtures of buses that `look` doesn't try, or that are mostly faults: none reads as another.
#[test]
fn no_bus_reads_as_another() {
    for name in ["cjtag", "i2c", "jtag-dap", "spi"] {
        let file = format!("../../testdata/decoders/{name}.tickwave");
        assert_eq!(reads_as(&[&file]), [""; 0], "{name}");
    }
    let jtag = "../../web/fixtures/identify-jtag.tickwave";
    assert_eq!(reads_as(&[jtag]), [""; 0]);
}

// ---- What else it says, and where it doesn't ----

#[test]
fn it_says_which_line_picks_up_another_and_which_follows_one() {
    let dir = tempfile::tempdir().unwrap();
    let clock = json!({"from": 1000, "wave": [[60, [40, 250, 250], 250, 9000]]});
    let file = draw(
        &dir,
        json!({
            "CLK": clock,
            "LOOSE": {"after": "CLK", "edges": "rises", "by": [2, 8], "lasts": [6, 18], "one_in": 2},
            "DATA": {"after": "CLK", "edges": "falls", "by": [5, 5], "one_in": 3},
            "WITH": {"after": "CLK", "edges": "rises", "by": [0, 0], "one_in": 3}
        }),
    );
    let text = said(&[&file]);
    let loose = "LOOSE: rests low but for pulses of 6 ns to 18 ns, and nearly all of its pulses come 2 ns to \
                 8 ns after CLK rises. Nothing drives it, by the look of it: it picks up CLK";
    assert!(line(&text, loose).is_some(), "{text}");
    assert!(
        line(
            &text,
            "DATA: nearly all of its edges come 5 ns after CLK falls"
        )
        .is_some(),
        "{text}"
    );
    let with = "WITH: nearly all of its edges come as CLK rises";
    assert!(line(&text, with).is_some(), "{text}");
    // The same data beside a clock of its own.
    let file = draw(
        &dir,
        json!({
            "CLK": {"from": 1000, "wave": [[60, [40, 250, 250], 250, 9000]]},
            "OTHER": {"from": 1700, "wave": [[60, [40, 311, 311], 311, 7000]]}
        }),
    );
    let text = said(&[&file]);
    assert!(line(&text, "Which follows which").is_none(), "{text}");
    assert!(line(&text, "never pauses").is_none(), "{text}");
}

#[test]
fn it_says_which_burst_is_unlike_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let bursts = |odd: i64| {
        let alike = json!([20, [40, 250, 250], 250, 90_000]);
        json!({"from": 1000, "wave": [alike, [odd, 250, 250], 250, 90_000, alike, [40, 250, 250], 250]})
    };
    let text = said(&[&draw(&dir, json!({"CLK": bursts(200)}))]);
    let odd = "CLK: 41 of 42 bursts are alike. The other: 2206 us to 2306.25 us";
    assert!(line(&text, odd).is_some(), "{text}");
    assert!(
        line(&text, "a picture of the first odd place").is_some(),
        "{text}"
    );
    let alike = draw(&dir, json!({"CLK": bursts(40)}));
    // The window begins inside the first burst, which may be as long as the rest.
    for args in [vec![&*alike], vec![&*alike, "--window", "11us..9ms"]] {
        let text = said(&args);
        assert!(line(&text, "Unlike the rest").is_none(), "{text}");
    }
    // The same of samples.
    let level = |value: f64, times: i64| json!({"value": value, "times": times, "noise": 0.01});
    let bursts = |odd: i64| {
        let alike = json!([12, level(0.1, 900), level(2.0, 60)]);
        let last = json!([12, level(0.1, 900), level(2.0, 60)]);
        let one = [level(0.1, 900), level(2.0, odd)];
        json!({"VSENSE": {"samples": [alike, one[0], one[1], last, level(0.1, 900)]}})
    };
    let text = said(&[&draw(&dir, bursts(300))]);
    let odd = "VSENSE: 24 of 25 bursts are alike. The other: 12.42 us to 12.72 us";
    assert!(line(&text, odd).is_some(), "{text}");
    let text = said(&[&draw(&dir, bursts(60))]);
    assert!(line(&text, "Unlike the rest").is_none(), "{text}");
}

#[test]
fn an_edge_too_many_is_called_a_guess() {
    let dir = tempfile::tempdir().unwrap();
    let clock = |glitch: Value| {
        let runs = json!([10, 250, 250]);
        json!({"CLK": {"from": 1000, "wave": [runs, glitch, [30, 250, 250], 500, runs]}})
    };
    let text = said(&[&draw(&dir, clock(json!([1, 39, 211])))]);
    let guess = "CLK: by a guess, 1 edge not on the wire, each with the clock upside down from there: \
                 6.039 us (upside down to 21.25 us)";
    assert!(line(&text, guess).is_some(), "{text}");
    let text = said(&[&draw(&dir, clock(json!([1, 250, 250])))]);
    assert!(line(&text, "guess").is_none(), "{text}");
}

#[test]
fn it_says_what_it_did_not_look_at() {
    let text = said(&["../../web/fixtures/unavailable.tickwave"]);
    assert!(
        line(&text, "  V: channel V is unavailable").is_some(),
        "{text}"
    );
    let text = said(&[ENERGY, "P"]);
    let worked_out = "  P: worked out from others, and its own values weren't looked at";
    assert!(line(&text, worked_out).is_some(), "{text}");
    let text = said(&["../../web/fixtures/middle-gap.tickwave"]);
    let gap = "  A: not recorded for 100 us: 600 us to 700 us";
    assert!(line(&text, gap).is_some(), "{text}");
    let text = said(&["../../web/fixtures/middle-gap.tickwave", "B"]);
    assert!(line(&text, "What wasn't looked at").is_none(), "{text}");
    let dir = tempfile::tempdir().unwrap();
    // Two clocks are one question.
    let clocks = json!({
        "A": {"from": 1000, "wave": [[900, 250, 250]]}, "B": {"from": 1100, "wave": [[900, 261, 261]]}
    });
    let text = said(&[&draw(&dir, clocks)]);
    assert_eq!(text.matches("can't be told").count(), 1, "{text}");
    // Seventeen busy lines, the last the least so.
    let lines = |n: usize| {
        let line = |k: usize| {
            (
                format!("D{k}"),
                json!({"from": 1000 + k, "wave": [[90 - k, 311 + k, 407]]}),
            )
        };
        Value::Object((0..n).map(line).collect())
    };
    let text = said(&[&draw(&dir, lines(17))]);
    assert!(
        line(&text, "No protocol was tried on D16: ").is_some(),
        "{text}"
    );
    let text = said(&[&draw(&dir, lines(16))]);
    assert!(line(&text, "No protocol was tried").is_none(), "{text}");
}

/// A list stops at forty rows and says how many it leaves out, and `--json` has them all.
#[test]
fn a_long_list_is_cut_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let lines = |n: usize| {
        let line = |k: usize| {
            (
                format!("D{k:02}"),
                json!({"from": 1000 + 100 * k, "wave": [500]}),
            )
        };
        draw(&dir, Value::Object((0..n).map(line).collect()))
    };
    let file = lines(43);
    let text = said(&[&file]);
    assert!(
        line(&text, "D39: ").is_some() && line(&text, "D40: ").is_none(),
        "{text}"
    );
    assert!(
        line(&text, "and 3 more channels, which --json gives").is_some(),
        "{text}"
    );
    assert_eq!(answer(&[&file])["channels"].as_array().unwrap().len(), 43);
    let text = said(&[&lines(40)]);
    assert!(line(&text, "more channels").is_none(), "{text}");
}

// ---- What it's asked ----

#[test]
fn a_window_and_channels_are_what_it_looks_at() {
    let dir = tempfile::tempdir().unwrap();
    let file = relay(&dir);
    // The first burst has none of the relay's edges.
    let text = said(&[&file, "--window", "0..9ms"]);
    assert!(
        line(&text, "Only 0 ms to 9 ms was looked at").is_some(),
        "{text}"
    );
    assert!(line(&text, "Unlike the rest").is_none(), "{text}");
    assert!(line(&text, "top.K1: low, no edges").is_some(), "{text}");
    let answer = answer(&[&file, "top.PWM", "top.K1", "top.PWM"]);
    let names: Vec<&Value> = answer["channels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| &c["name"])
        .collect();
    assert_eq!(names, ["top.PWM", "top.K1"]);
    assert_eq!(
        answer["unlike"],
        json!([]),
        "what stands out is another channel's"
    );
    // Past the recording's end, it's what there is, and it says so.
    let cut =
        " Only 0 us to 1040.01 us was looked at, which is all the recording has of the window.";
    let past = said(&[SWD, "--window", "0ms..9s"]);
    assert!(past.contains(cut), "{past}");
    assert_eq!(past.replacen(cut, "", 1), said(&[SWD]));
}

#[test]
fn a_channel_that_is_not_there_exits_with_5_and_says_what_is() {
    let run = |args: &[&str]| {
        let run = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .args(args)
            .output()
            .unwrap();
        let err = String::from_utf8(run.stderr).unwrap();
        (run.status.code().unwrap(), run.stdout.is_empty(), err)
    };
    let (status, silent, err) = run(&["look", SWD, "SWDIO", "swclk"]);
    let says =
        format!("Error: {SWD}: no channel \"swclk\"; the recording has [\"SWCLK\", \"SWDIO\"]\n");
    assert_eq!((status, silent, err), (5, true, says));
    assert_eq!(run(&["look", SWD, "--window", "nine"]).0, 2);
    assert_eq!(run(&["look", "no-such-file.tickwave"]).0, 1);
}

/// A name can't act on the terminal it's shown on, and one that could has no command to paste.
#[test]
fn a_name_does_nothing_to_a_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let name = "D\u{1b}[2J\u{202e}";
    let file = draw(
        &dir,
        json!({name: drawing("high", &uart(TEXT, 1_000_000, 8681))}),
    );
    for args in [vec![&*file], vec![&*file, name], vec![&*file, "--json"]] {
        let text = said(&args);
        assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text:?}");
    }
    assert_eq!(answer(&[&file])["channels"][0]["name"], name);
    let clocks = json!({
        name: {"from": 1000, "wave": [[900, 250, 250]]}, "B": {"from": 1100, "wave": [[900, 261, 261]]}
    });
    let text = said(&[&draw(&dir, clocks)]);
    assert!(line(&text, "can't be told").is_some(), "{text}");
    assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text:?}");
    // No command names it.
    let clocks = json!({
        name: {"from": 1000, "wave": [clocked(250), clocked(83)]},
        "E": {"after": name, "edges": "falls", "by": [4, 8], "one_in": 3}
    });
    let [log, k1] = ["top.LOG", "top.K1"].map(|c| times(&relay(&dir), c));
    let beside = json!({"LOG": drawing("high", &log), name: drawing("low", &k1)});
    for (channels, says) in [(clocks, "Which follows which"), (beside, "Unlike the rest")] {
        let text = said(&[&draw(&dir, channels)]);
        assert!(line(&text, says).is_some(), "{text}");
        assert!(line(&text, "tickwave measure").is_none(), "{text}");
        assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text:?}");
    }
    // Its odd pulses are shown without naming it.
    let odd = json!({name: drawing("high", &times(&relay(&dir), "top.LOG"))});
    let text = said(&[&draw(&dir, odd)]);
    assert!(
        line(&text, "a picture of the first odd place").is_some(),
        "{text}"
    );
    assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text:?}");
    let file = draw(
        &dir,
        json!({name: drawing("high", &uart(TEXT, 1_000_000, 8681))}),
    );
    let (_, _, err) = tickwave(&["look", &file, "NO"]);
    assert!(!err.contains(['\u{1b}', '\u{202e}']), "{err:?}");
}

/// Every command it gives runs as it's written, whatever the names hold.
#[test]
fn every_command_it_gives_runs() {
    let dir = tempfile::tempdir().unwrap();
    let relay = relay(&dir);
    let odd = at(&dir, "it's a $(name) & more.tickwave");
    std::fs::copy(SWD, &odd).unwrap();
    let spaced = serial(TEXT.iter().map(|b| even(*b, 7)), 8681);
    let spaced = json!({"a 'log', baud=9600": drawing("high", &spaced)});
    let spaced = drawn::recording(&json!({"channels": spaced}));
    let named = at(&dir, "-named.tickwave");
    std::fs::write(&named, spaced).unwrap();
    let repo = std::env::current_dir().unwrap().join("../..");
    let fixture = |name: &str| repo.join(name).to_str().unwrap().to_owned();
    let names = draw(
        &dir,
        json!({
            "-l 'og $(x)": drawing("high", &times(&relay, "top.LOG")),
            "K 1": drawing("low", &times(&relay, "top.K1")),
            "-c;1": {"from": 1000, "wave": [[900, 250, 250]]},
            "c 2": {"from": 1100, "wave": [[900, 261, 261]]}
        }),
    );
    // Two speeds, and names that read as options and as some edges of others.
    let apart = tempfile::tempdir().unwrap();
    let clocks = draw(
        &apart,
        json!({
            "-c k:rise": {"from": 1000, "wave": [clocked(250), clocked(83)]},
            "data": {"after": "-c k:rise", "edges": "falls", "by": [4, 8], "one_in": 3}
        }),
    );
    let runs: [Vec<String>; 13] = [
        vec![names],
        vec![clocks.clone()],
        vec![clocks, "--window=10us..190us".into()],
        vec![relay.clone()],
        vec![relay.clone(), "top.LOG".into()],
        vec![relay, "--window=5ms..140ms".into()],
        vec![odd],
        vec!["./-named.tickwave".into()],
        vec![fixture("web/fixtures/energy.tickwave")],
        vec![fixture("testdata/decoders/smbus.tickwave"), "SDA".into()],
        vec![
            fixture("testdata/decoders/can.tickwave"),
            "--window=2400us..3500us".into(),
        ],
        vec![fixture("testdata/decoders/jtag-dap.tickwave")],
        vec![fixture("testdata/import/demo-mixed.sr")],
    ];
    let mut kinds = [0; 4];
    for args in runs {
        let run = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .arg("look")
            .args(&args)
            .current_dir(&dir)
            .output();
        let text = String::from_utf8(run.unwrap().stdout).unwrap();
        let ran = shared::run_commands(&dir, &text, ["look ", "decode ", "render ", "measure "]);
        for (all, n) in kinds.iter_mut().zip(ran) {
            *all += n;
        }
    }
    assert!(kinds.iter().all(|&n| n >= 5), "{kinds:?}");
}

/// The command the answer to `file` gives after a line that has `what`, and what it writes.
fn next(dir: &TempDir, file: &str, what: &str) -> Option<(String, String)> {
    let text = said(&[file]);
    let mut lines = text.lines().skip_while(|l| !l.contains(what)).skip(1);
    let command = lines.next()?.strip_prefix("    tickwave ")?;
    let (ok, out, err) = tickwave(&command.split(' ').collect::<Vec<_>>());
    assert!(ok, "{command}: {err}");
    Some((command.replace(dir.path().to_str().unwrap(), "DIR"), out))
}

/// Where odd pulses come just after another channel's edges, the answer leads to how long after. Not
/// where that would time other edges than theirs, or none.
#[test]
fn odd_pulses_after_an_edge_lead_to_how_long_after() {
    let dir = tempfile::tempdir().unwrap();
    let file = relay(&dir);
    let [log, relay] = ["top.LOG", "top.K1"].map(|c| times(&file, c));
    let after = |relay: Vec<u64>| {
        let file = dump(&dir, &[("LOG", true, log.clone()), ("K1", false, relay)]);
        let text = said(&[&file]);
        assert!(line(&text, " of an edge of top.K1, ").is_some(), "{text}");
        next(
            &dir,
            &file,
            "how long after an edge of top.K1 the next of top.LOG comes:",
        )
    };
    let moved = |by: i64| {
        relay
            .iter()
            .map(|t| t.wrapping_add_signed(by))
            .collect::<Vec<_>>()
    };
    let (command, says) = after(moved(0)).unwrap();
    assert_eq!(command, "measure DIR/drawn.vcd top.LOG --after=top.K1:edge");
    assert!(
        line(&says, "      8  700 ns  700 ns       700 ns").is_some(),
        "{says}"
    );
    let text = said(&[&file, "--window=5ms..140ms"]);
    let command = " top.LOG --window 5ms..140ms --after=top.K1:edge";
    assert!(line(&text, command).is_some(), "{text}");
    assert_eq!(after(moved(700)), None, "at the edges");
    assert_eq!(after(moved(1400)), None, "before them");
    assert_eq!(after(moved(-9000)), None, "more than a bit after them");
    let more = (0..9).map(|k| 145_000_000 + 10_000 * k);
    let more: Vec<u64> = relay.iter().copied().chain(more).collect();
    assert_eq!(after(more), None, "beside the fewer of them");
}

/// Edges of a channel that switches all the time, those at `at` among them, and none other near those.
fn switching(at: &[u64], end: u64) -> Vec<u64> {
    let others = (0..)
        .map(|k| 100_000 + 97_000 * k + 7919 * k % 31_000)
        .take_while(|&t| t < end)
        .filter(|&t| at.iter().all(|a| a.abs_diff(t) > 40_000));
    let mut edges: Vec<u64> = others.chain(at.iter().copied()).collect();
    edges.sort_unstable();
    edges
}

/// A pulse on a line at rest is where it begins, however long it lasts: whose edge set it off lies there.
#[test]
fn what_sets_off_a_pulse_at_rest_is_named_however_long_it_lasts() {
    for lasts in [300, 13_000, 30_000, 56_000] {
        let dir = tempfile::tempdir().unwrap();
        let (mut log, mut begin) = (Vec::new(), Vec::new());
        for k in 0..12u64 {
            log.extend(uart(TEXT, 1_000_000 + 9_000_000 * k, 8681));
            let at = 8_200_000 + 9_000_000 * k + 12_347 * k;
            log.extend([at, at + lasts]);
            begin.push(at);
        }
        let sets_off: Vec<u64> = begin.iter().map(|t| t - 700).collect();
        let pwm = switching(&sets_off, 110_000_000);
        let file = dump(&dir, &[("LOG", true, log), ("PWM", false, pwm)]);
        let told = answer(&[&file]);
        let odd = &told["unlike"][0];
        assert_eq!(odd["at"], json!(begin), "{lasts}");
        assert_eq!(odd["no_nearer"], json!([]), "{lasts}");
        let text = said(&[&file]);
        let beside =
            "All 12 lie within 700 ns of an edge of top.PWM, 700 ns after it at the median";
        assert!(line(&text, beside).is_some(), "{text}");
    }
}

/// What makes a burst unlike the rest may be anywhere in it: here a channel's edge ends it.
#[test]
fn what_ends_a_burst_early_is_not_said_to_be_nowhere_near() {
    let dir = tempfile::tempdir().unwrap();
    let (mut clock, mut ends, mut t) = (Vec::new(), Vec::new(), 1_000_000);
    for k in 0..80u64 {
        let edges = if k % 11 == 5 { 30 + 20 * (k / 11) } else { 200 };
        clock.extend((0..edges).map(|e| t + 250 * e));
        if edges < 200 {
            ends.push(t + 250 * edges - 350);
        }
        t += 200_000;
    }
    let stop = switching(&ends, t);
    let file = dump(&dir, &[("CLK", false, clock), ("STOP", false, stop)]);
    let told = answer(&[&file]);
    let odd = &told["unlike"][0];
    assert_eq!(
        (&odd["what"], &odd["alike"]),
        (&json!("bursts"), &json!(73))
    );
    assert_eq!(odd["no_nearer"], json!([]));
}

/// Where a clock runs at two speeds, the answer leads to its periods. Not where it pauses, nor for a
/// line that has several lengths and is no clock.
#[test]
fn a_clock_of_two_speeds_leads_to_its_periods() {
    let dir = tempfile::tempdir().unwrap();
    let what = "the periods of CLK, each length with where it first comes:";
    let clock = |wave: Value| {
        let data = json!({"after": "CLK", "edges": "falls", "by": [4, 8], "one_in": 3});
        let file = draw(
            &dir,
            json!({"CLK": {"from": 1000, "wave": wave}, "DATA": data}),
        );
        let text = said(&[&file]);
        assert!(line(&text, " after CLK falls").is_some(), "{text}");
        next(&dir, &file, what)
    };
    let (command, says) = clock(json!([clocked(250), clocked(83)])).unwrap();
    assert_eq!(command, "measure DIR/drawn.tickwave CLK");
    for length in ["  166 ns  ", "  500 ns  "] {
        assert!(line(&says, length).is_some(), "{says}");
    }
    assert_eq!(
        clock(json!([clocked(250), clocked(250)])),
        None,
        "one speed"
    );
    let words = json!([[90, [8, 250, 250], 250, {"any": [1500, 1700]}]]);
    assert_eq!(clock(words), None, "a pause after each word");
    // A loose lead picks up any line that's busy, so what it follows needn't be a clock.
    let loose =
        json!({"after": "BUSY", "edges": "rises", "by": [2, 8], "one_in": 3, "lasts": [6, 18]});
    let busy = json!({"from": 1000, "wave": [clocked(250), clocked(83)]});
    let text = said(&[&draw(&dir, json!({"BUSY": busy, "NC": loose}))]);
    assert!(
        line(&text, " BUSY rises").is_some() && line(&text, "tickwave measure").is_none(),
        "{text}"
    );
    // The first two have lines of many lengths, the last a few stretched bits.
    for other in [
        "import/demo-logic.vcd",
        "import/demo-mixed.sr",
        "decoders/i2c.tickwave",
    ] {
        let text = said(&[&format!("../../testdata/{other}")]);
        assert!(line(&text, "Which follows which").is_some(), "{text}");
        assert!(line(&text, "tickwave measure").is_none(), "{text}");
    }
}

/// A clock that SWD was read by, three times as fast from its fourth poll on.
#[test]
fn a_clock_read_at_two_speeds_leads_to_its_periods() {
    let dir = tempfile::tempdir().unwrap();
    let mut lines = [Wire::new(false), Wire::new(true)];
    for k in 0..12 {
        poll(&mut lines, 100_000 + 2_000_000 * k, &READS, false);
    }
    let from = 6_000_000;
    for line in &mut lines {
        let later = line.edges.iter_mut().filter(|t| **t > from);
        later.for_each(|t| *t = from + (*t - from) / 3);
    }
    let file = pair(&dir, ["CLK", "DIO"], lines, [false, true]);
    let what = "the periods of top.CLK, each length with where it first comes:";
    let (command, _) = next(&dir, &file, what).unwrap();
    assert_eq!(command, "measure DIR/drawn.vcd top.CLK");
}

/// Nothing but the answer is written, and it says which version wrote it.
#[test]
fn the_json_is_one_object_on_a_line() {
    let text = said(&[ENERGY, "--json"]);
    let version = env!("CARGO_PKG_VERSION");
    let starts = format!(
        r#"{{"format":"tickwave-answer/1","tickwave":"{version}","command":"look","recording":{{"#
    );
    assert!(text.starts_with(&starts), "{text}");
    assert!(text.ends_with("}\n"), "{text}");
    assert_eq!(text.lines().count(), 1, "{text}");
}

/// Each channel says where it's known, of what was asked for, and where not.
#[test]
fn a_channel_says_where_it_is_known() {
    let known = |args: &[&str]| {
        let answer = answer(args);
        let of = |c: &Value| {
            let unknown = ["count", "ticks", "samples", "first"].map(|k| c["unknown"][k].clone());
            (c["known"].clone(), Value::from(unknown.to_vec()))
        };
        answer["channels"]
            .as_array()
            .unwrap()
            .iter()
            .map(of)
            .collect::<Vec<_>>()
    };
    let gap = "../../web/fixtures/middle-gap.tickwave";
    let all = known(&[gap, "A"]);
    let length = answer(&[gap])["recording"]["length"].clone();
    assert_eq!(
        all,
        [(
            json!([0, length]),
            json!([1, 100_000, 0, [[600_000, 700_000]]])
        )]
    );
    // Of a window that begins in the gap.
    let part = known(&[gap, "A", "--window", "650us..800us"]);
    assert_eq!(
        part,
        [(
            json!([650_000, 800_000]),
            json!([1, 50_000, 0, [[650_000, 700_000]]])
        )]
    );
    // One that holds nothing else.
    let none = known(&[gap, "A", "--window", "610us..620us"]);
    assert_eq!(none[0].1, json!([1, 10_000, 0, [[610_000, 620_000]]]));
    assert_eq!(known(&[ENERGY, "P"]), [(json!(null), json!([0, 0, 0, []]))]);
}

/// Lengths that differ by less than a hundredth are counted together. Their median is a length there
/// can be: a whole number of the source's ticks.
/// One figure stands alone for lengths that are near it. Else from where to where they are comes with it.
#[test]
fn a_figure_is_near_every_length_it_stands_for() {
    let dir = tempfile::tempdir().unwrap();
    let pulses = |high: [u64; 6]| {
        let mut at = 1000;
        let edges = high.map(|long| {
            at += 100_000;
            [at - long, at]
        });
        dump(&dir, &[("A", false, edges.concat())])
    };
    let high = |file: &str| {
        let text = said(&[file, "top.A"]);
        line(&text, "high pulses:").unwrap().trim().to_owned()
    };
    let spread = pulses([3580, 3790, 3900, 4140, 3700, 4000]);
    assert_eq!(
        high(&spread),
        "high pulses: 3.79 us (3.58 us to 4.14 us) × 6"
    );
    let near = pulses([3800, 3700, 3900, 3850, 3750, 3800]);
    assert_eq!(high(&near), "high pulses: 3.8 us × 6");
}

#[test]
fn a_median_is_a_whole_number_of_ticks() {
    let dir = tempfile::tempdir().unwrap();
    let wave: Vec<i64> = (0..40).map(|k| 8600 + 7 * (k % 8)).collect();
    let file = draw(&dir, json!({"A": {"from": 1000, "wave": wave}}));
    let answer = answer(&[&file]);
    let class = &answer["channels"][0]["lengths"]["all"][0];
    assert_ne!(class["least"], class["most"], "{class}");
    assert!(class["median"].is_i64(), "{class}");
}

/// 20 million edges, which would take 160 MB if they were held.
#[cfg(target_os = "linux")]
#[test]
fn a_long_capture_is_looked_at_in_128_mib() {
    let peak = shared::peak(&["../../web/fixtures/burst.tickwave"]);
    assert!(peak < 128, "{peak} MiB");
}

/// A copy of a line has all its faults, and its edges beside every one of them, which says nothing.
/// A clock with two data lines is told with one of them.
#[test]
fn a_copy_of_a_line_is_not_told_twice() {
    let dir = tempfile::tempdir().unwrap();
    let first = relay(&dir);
    let (log, k1) = (times(&first, "top.LOG"), times(&first, "top.K1"));

    let copy = log.iter().map(|t| t + 40).collect();
    let file = dump(
        &dir,
        &[("LOG", true, log), ("COPY", true, copy), ("K1", false, k1)],
    );
    let told = answer(&[&file]);
    assert_eq!(told["follows"][0]["channel"], "top.COPY");
    let unlike = told["unlike"].as_array().unwrap();
    let beside = unlike[0]["beside"].as_array().unwrap();
    let names = [&unlike[0]["channel"], &beside[0]["channel"]];
    assert_eq!(
        (unlike.len(), beside.len(), names),
        (1, 1, [&json!("top.LOG"), &json!("top.K1")])
    );

    let write: &[(u8, bool)] = &[(0xA0, true), (0x10, true), (0x5A, true)];
    let [scl, sda] = i2c(&[write; 4]);
    let other: &[(u8, bool)] = &[(0xB2, true), (0x31, true), (0x07, true)];
    let [_, sda2] = i2c(&[other; 4]);
    let file = dump(
        &dir,
        &[
            ("C", true, scl.edges),
            ("D", true, sda.edges),
            ("D2", true, sda2.edges),
        ],
    );
    assert_eq!(reads_as(&[&file]).len(), 1);
}
