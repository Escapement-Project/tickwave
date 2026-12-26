//! `tickwave look`: what it says of a capture, and what it stays silent on.

mod common;
#[path = "../../look/tests/drawn/mod.rs"]
mod drawn;

use std::path::Path;
use std::process::Command;

use common::{tickwave, uart, vcd};
use serde_json::{Value, json};
use tempfile::TempDir;

const ENERGY: &str = "../../web/fixtures/energy.tickwave";
const SWD: &str = "../../testdata/decoders/swd-wait-runs.tickwave";
const CAN: &str = "../../testdata/decoders/can.tickwave";
const SMBUS: &str = "../../testdata/decoders/smbus.tickwave";
const TEXT: &[u8] = b"boot: clocks up, 3 sensors found. Temperature 21.5, battery 3.92 V\r\n";

/// What `look` writes with `args`, which it has to answer.
fn said(args: &[&str]) -> String {
    let (ok, out, err) = tickwave(&[&["look"], args].concat());
    assert!(ok, "{args:?}: {err}");
    out
}

fn answer(args: &[&str]) -> Value {
    serde_json::from_str(&said(&[args, &["--json"]].concat())).unwrap()
}

fn at(dir: &TempDir, name: &str) -> String {
    dir.path().join(name).to_str().unwrap().to_owned()
}

/// A recording of `channels`, as testdata/look/README.md describes them.
fn draw(dir: &TempDir, channels: Value) -> String {
    let path = at(dir, "drawn.tickwave");
    std::fs::write(&path, drawn::recording(&json!({ "channels": channels }))).unwrap();
    path
}

/// A capture of `channels` as a VCD file has them, each a level and its edges in ns.
fn dump(dir: &TempDir, channels: &[(&str, bool, Vec<u64>)]) -> String {
    let last = channels.iter().filter_map(|c| c.2.last()).max().unwrap();
    let path = at(dir, "drawn.vcd");
    std::fs::write(&path, vcd(channels, last + 1_000_000)).unwrap();
    path
}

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

/// The line that has `what`, or none.
fn line<'a>(text: &'a str, what: &str) -> Option<&'a str> {
    text.lines().find(|l| l.contains(what))
}

// ---- Wires ----

/// A line's edges as its levels are set.
struct Wire {
    level: bool,
    edges: Vec<u64>,
}

impl Wire {
    fn new(level: bool) -> Self {
        let edges = Vec::new();
        Self { level, edges }
    }

    fn set(&mut self, at: u64, level: bool) {
        if level != self.level {
            self.edges.push(at);
            self.level = level;
        }
    }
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

/// I2C's two lines at 100 kHz: each message's bytes, each with whether it's acknowledged.
fn i2c(messages: &[&[(u8, bool)]]) -> [Wire; 2] {
    let (mut scl, mut sda) = (Wire::new(true), Wire::new(true));
    let mut t = 1_000_000;
    for message in messages {
        sda.set(t, false);
        t += 5000;
        scl.set(t, false);
        for &(byte, acknowledged) in *message {
            let bits = (0..8).rev().map(|b| byte >> b & 1 == 1);
            for bit in bits.chain([!acknowledged]) {
                sda.set(t + 1000, bit);
                scl.set(t + 5000, true);
                t += 10_000;
                scl.set(t, false);
            }
        }
        sda.set(t + 1000, false);
        scl.set(t + 5000, true);
        sda.set(t + 10_000, true);
        t += 400_000;
    }
    [scl, sda]
}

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
    assert!(line(&text, "none answered").is_some(), "{text}");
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
    // A byte whose stop bit is low, among good ones.
    let mut frames: Vec<Vec<bool>> = TEXT.iter().map(plain).collect();
    frames[30].extend([false, true]);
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
        ("a wrong stop bit", true, serial(frames.into_iter(), 8681)),
        ("fifteen bytes", true, sent(&TEXT[..15])),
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
    // All of it has an error flag and a frame cut short. Two frames are too few.
    assert_eq!(reads_as(&[CAN]), [""; 0]);
    let few = "2400us..2650us";
    let text = said(&[CAN, "--window", few]);
    assert!(line(&text, "CAN, CAN").is_none(), "{text}");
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

/// The fixtures of buses that `look` doesn't try, or that hold faults: none reads as another.
#[test]
fn no_bus_reads_as_another() {
    for name in ["cjtag", "i2c", "jtag-dap", "spi", "uart"] {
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
    // Past the recording's end, it's what there is.
    let whole = said(&[SWD]);
    assert_eq!(said(&[SWD, "--window", "0ms..9s"]), whole);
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
    let runs: [Vec<String>; 10] = [
        vec![names],
        vec![relay.clone()],
        vec![relay, "top.LOG".into()],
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
    let bin = Path::new(env!("CARGO_BIN_EXE_tickwave")).parent().unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let shell = |command: &str| {
        let mut sh = Command::new("sh");
        sh.args(["-c", command])
            .current_dir(&dir)
            .env("PATH", &path);
        sh.output().unwrap()
    };
    let mut kinds = [0; 3];
    for args in runs {
        let run = Command::new(bin.join("tickwave"))
            .arg("look")
            .args(&args)
            .current_dir(&dir)
            .output();
        let text = String::from_utf8(run.unwrap().stdout).unwrap();
        let commands: Vec<&str> = text
            .lines()
            .filter_map(|l| l.strip_prefix("    tickwave "))
            .collect();
        assert!(!commands.is_empty(), "{args:?}: {text}");
        for command in commands {
            let ran = shell(&format!("tickwave {command}"));
            let err = String::from_utf8_lossy(&ran.stderr);
            assert!(ran.status.success(), "{command}: {err}");
            let kind = ["look ", "decode ", "render "]
                .iter()
                .position(|k| command.starts_with(k));
            kinds[kind.unwrap()] += 1;
        }
    }
    assert!(kinds.iter().all(|&n| n >= 5), "{kinds:?}");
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
    use std::os::unix::process::ExitStatusExt;

    let mut command = Command::new(env!("CARGO_BIN_EXE_tickwave"));
    let burst = "../../web/fixtures/burst.tickwave";
    let command = command
        .args(["look", burst])
        .stdout(std::process::Stdio::null());
    #[expect(clippy::zombie_processes, reason = "wait4 waits for it")]
    let child = command.spawn().unwrap();
    // SAFETY: an rusage is numbers alone, which may all be zero.
    let (mut status, mut usage) = (0, unsafe { std::mem::zeroed::<libc::rusage>() });
    // SAFETY: both pointers are to live values of the types wait4 writes.
    let pid = unsafe { libc::wait4(child.id() as i32, &mut status, 0, &mut usage) };
    assert_eq!(pid, child.id() as i32);
    assert!(std::process::ExitStatus::from_raw(status).success());
    let peak = usage.ru_maxrss / 1024;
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
