//! What `tickwave decode` says where its channels or settings look wrong.

use std::fs;

mod common;

use common::{polls, tickwave, uart, vcd};

const BIT: u64 = 8681;

/// `decode` of a capture of a console line `TX`, a clock `CLK`, a line `SLOW` that is low for 3 ms
/// at a time, a line `FELL` that falls once and a line `QUIET` that never moves, with `args`: its
/// output, and what it says from "Warning" on. It ends well either way.
fn decode(args: &[&str]) -> (String, String) {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("lines.vcd");
    let text: Vec<u8> = b"boot: spi flash ok, adc ready\r\n".repeat(8);
    let clock = (0..2000).map(|k| 100 + 500 * k).collect();
    let slow = (1..10).map(|k| 3_000_000 * k).collect();
    let lines = [
        ("TX", true, uart(&text, 40_000, BIT)),
        ("CLK", false, clock),
        ("SLOW", true, slow),
        ("FELL", true, vec![5_000_000]),
        ("QUIET", true, vec![]),
    ];
    fs::write(&capture, vcd(&lines, 40_000_000)).unwrap();
    let path = capture.to_str().unwrap();
    let (ok, out, err) = tickwave(&[&["decode", path], args].concat());
    assert!(ok, "{args:?}: {err}");
    let warned = err.lines().filter(|l| l.starts_with("Warning: "));
    let warned = warned.map(|l| l.split(&format!("{path}: ")).last().unwrap());
    (out, warned.collect::<Vec<_>>().join("\n"))
}

/// The settings of a `uart` given only `baud`, as the line says them.
fn settings(baud: &str) -> String {
    format!(
        "baud={baud}, measure=off, data=8, parity=none, stop=1, msb_first=off, inverted=off, pulse_at_least=0 ns"
    )
}

/// Breaks alone are no bytes, and a UART is run for its bytes. Every form of the output says it.
#[test]
fn nothing_found_on_a_line_with_edges_names_the_channel_and_the_settings() {
    let uart = "uart:line=top.SLOW,baud=115200";
    let nothing = format!(
        "uart: found no byte in the 9 edges it read of top.SLOW. Check the channel and the \
         settings: {}",
        settings("115200")
    );
    for form in [&[][..], &["--json"], &["--list"]] {
        let (out, said) = decode(&[&["-d", uart], form].concat());
        assert_eq!(said, nothing, "{form:?}");
        assert!(!out.contains("found no byte"), "{form:?}: {out}");
    }
    let (_, said) = decode(&["-d", "swd:SWCLK=top.SLOW,SWDIO=top.QUIET", "-d", "adiv5"]);
    let swd = "swd: found nothing in the 9 edges it read of top.SLOW and top.QUIET. Check the \
               channels and the settings: turnaround=1, orundetect=off, pulse_at_least=0 ns";
    assert_eq!(said, swd);
}

/// All a `clock` finds is summaries, so it's run for them. It finds none on a line that never rises.
#[test]
fn a_decoder_of_summaries_alone_is_run_for_them() {
    let (out, said) = decode(&["-d", "clock:clock=top.CLK"]);
    assert!(out.contains("clock/session: 1\n"), "{out}");
    assert_eq!(said, "");
    let (_, said) = decode(&["-d", "clock:clock=top.FELL"]);
    let nothing = "clock: found nothing in the 1 edge it read of top.FELL. ";
    assert!(said.starts_with(nothing), "{said}");
}

/// The line counts what the output counts, and names the rate that was given.
#[test]
fn many_framing_errors_name_the_settings() {
    for baud in ["57600", "100000", "230400"] {
        let uart = format!("uart:line=top.TX,baud={baud}");
        let (out, said) = decode(&["-d", &uart]);
        let count = |kind: &str| {
            let line = out.lines().find_map(|l| l.strip_prefix(kind));
            line.unwrap().to_owned()
        };
        let (bytes, wrong) = (count("uart/byte: "), count("uart/framing: "));
        let want = format!(
            "uart: {wrong} of the {bytes} bytes it found have a framing error. Check the channel \
             and the settings: {}",
            settings(baud)
        );
        assert_eq!(said, want, "{out}");
    }
}

/// A decode that finds what is there says nothing, nor does one of a line without edges, of kinds
/// that aren't there beside others that are, or of a span with nothing in it.
#[test]
fn a_decode_that_reads_its_line_says_nothing_of_the_settings() {
    let tx = "uart:line=top.TX,baud=115200";
    for args in [
        &["-d", tx][..],
        &["-d", tx, "--list"],
        &["-d", tx, "--kinds", "framing"],
        &["-d", tx, "--from", "39ms", "--to", "40ms"],
        &["-d", "uart:line=top.QUIET"],
    ] {
        assert_eq!(decode(args).1, "", "{args:?}");
    }
}

/// On a bus where nobody answers there are no bytes, and nothing is wrong with the channels, unless
/// they're swapped.
#[test]
fn a_bus_nobody_answers_on_was_read_as_it_should_be() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("polls.vcd");
    fs::write(&capture, polls(&[0x51 << 1; 9])).unwrap();
    let decode = |channels: &str, args: &[&str]| {
        let given = ["decode", capture.to_str().unwrap(), "-d", channels];
        let (ok, out, err) = tickwave(&[&given[..], args].concat());
        assert!(ok, "{err}");
        (out, err)
    };
    let (out, _) = decode("i2c:scl=top.SCL,sda=top.SDA", &[]);
    assert!(out.contains("i2c/no-answer: 9\n"), "{out}");
    // Whatever is asked for of it, though that has neither the addresses nor the missing answers.
    for args in [
        &[][..],
        &["--kinds", "transfer"],
        &["--kinds", "transfer,no-answer"],
        &["--kinds", "byte", "--list"],
        &["--from", "1.5ms", "--to", "1.6ms"],
    ] {
        let (_, err) = decode("i2c:scl=top.SCL,sda=top.SDA", args);
        assert!(!err.contains("Warning: "), "{args:?}: {err}");
        let (_, err) = decode("i2c:scl=top.SDA,sda=top.SCL", args);
        assert!(
            err.contains("i2c: found no byte in the "),
            "{args:?}: {err}"
        );
    }
}

/// A clock whose data line never moves carries no address, so that nobody answered says nothing.
#[test]
fn a_bus_without_an_address_names_its_channels() {
    let (_, said) = decode(&["-d", "i2c:scl=top.CLK,sda=top.QUIET"]);
    let nothing = "i2c: found no byte in the 2,000 edges it read of top.CLK and top.QUIET. ";
    assert!(said.starts_with(nothing), "{said}");
}
