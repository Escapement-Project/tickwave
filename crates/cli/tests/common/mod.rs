//! What the CLI's tests share: running `tickwave`, and running a program the tests write.

#![allow(dead_code)]

use std::process::{Command, Output};
use std::time::Duration;

/// `tickwave` run with `args`: whether it succeeded, and its output and its errors.
pub fn tickwave(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// `command`'s output, run again while the system refuses its program as busy ("Text file
/// busy"): a file a test writes and then runs is held open by any child another test's thread
/// forks meanwhile, until that child's exec.
pub fn output(command: &mut Command) -> Output {
    loop {
        match command.output() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(20))
            }
            run => return run.unwrap(),
        }
    }
}

/// A VCD file in ns, each channel by its name, its level at 0 and the times it changes at.
pub fn vcd(channels: &[(&str, bool, Vec<u64>)], end: u64) -> String {
    let code = |k: usize| char::from(b'!' + k as u8);
    let mut text = "$timescale 1ns $end\n$scope module top $end\n".to_owned();
    for (k, (name, ..)) in channels.iter().enumerate() {
        text += &format!("$var wire 1 {} {name} $end\n", code(k));
    }
    text += "$upscope $end\n$enddefinitions $end\n#0\n";
    let mut changes = vec![];
    for (k, (_, starts, edges)) in channels.iter().enumerate() {
        text += &format!("{}{}\n", u8::from(*starts), code(k));
        let level = |n: usize| starts ^ n.is_multiple_of(2);
        changes.extend(edges.iter().enumerate().map(|(n, t)| (*t, k, level(n))));
    }
    changes.sort();
    for (t, k, level) in changes {
        text += &format!("#{t}\n{}{}\n", u8::from(level), code(k));
    }
    text + &format!("#{end}\n")
}

/// The edges of a UART line, idle high, that sends `bytes` from `at`, 8N1 at `bit` ns a bit.
pub fn uart(bytes: &[u8], at: u64, bit: u64) -> Vec<u64> {
    let (mut edges, mut level, mut t) = (vec![], true, at);
    for byte in bytes {
        let bits = (0..8).map(|k| byte >> k & 1 == 1);
        for next in [false].into_iter().chain(bits).chain([true]) {
            if next != level {
                edges.push(t);
                level = next;
            }
            t += bit;
        }
    }
    edges
}

/// An I2C bus at 100 kHz whose controller sends each of `asked`, an address and whether it reads, a
/// millisecond apart, and gets no answer.
pub fn polls(asked: &[u8]) -> String {
    let (mut scl, mut sda) = (vec![], vec![]);
    for (byte, start) in asked.iter().zip((1..).map(|k| k * 1_000_000)) {
        // Nobody pulls the line down after it.
        let bits = (0..8).map(|k| byte >> (7 - k) & 1 == 1).chain([true]);
        sda.push(start);
        scl.push(start + 5_000);
        let (mut level, mut at) = (false, start + 5_000);
        // The line goes low again for the stop.
        for (k, bit) in bits.chain([false]).enumerate() {
            if bit != level {
                sda.push(at + 1_000);
                level = bit;
            }
            scl.push(at + 5_000);
            at += 10_000;
            if k < 9 {
                scl.push(at);
            }
        }
        sda.push(at);
    }
    let end = (asked.len() as u64 + 1) * 1_000_000;
    vcd(&[("SCL", true, scl), ("SDA", true, sda)], end)
}
