//! What the tests of `tickwave look` share: captures drawn for them, and what it says of one.

#![allow(dead_code)]

#[path = "../../../look/tests/drawn/mod.rs"]
pub mod drawn;

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::common::{tickwave, vcd};

/// What `look` writes with `args`, which it has to answer.
pub fn said(args: &[&str]) -> String {
    let (ok, out, err) = tickwave(&[&["look"], args].concat());
    assert!(ok, "{args:?}: {err}");
    out
}

pub fn answer(args: &[&str]) -> Value {
    serde_json::from_str(&said(&[args, &["--json"]].concat())).unwrap()
}

/// The most memory that `look` with `args` has at once, in MiB.
#[cfg(target_os = "linux")]
pub fn peak(args: &[&str]) -> i64 {
    peak_of("look", args)
}

/// The most memory that `command` with `args` has at once, in MiB, past what the program has before it
/// does anything: a build for tests is large, and grows with what it links.
#[cfg(target_os = "linux")]
pub fn peak_of(command: &str, args: &[&str]) -> i64 {
    let all: Vec<&str> = [command].into_iter().chain(args.iter().copied()).collect();
    resident(&all) - resident(&["--version"])
}

#[cfg(target_os = "linux")]
fn resident(args: &[&str]) -> i64 {
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Command, ExitStatus, Stdio};

    let mut tickwave = Command::new(env!("CARGO_BIN_EXE_tickwave"));
    let tickwave = tickwave.args(args).stdout(Stdio::null());
    #[expect(clippy::zombie_processes, reason = "wait4 waits for it")]
    let child = tickwave.spawn().unwrap();
    // SAFETY: an rusage is numbers alone, which may all be zero.
    let (mut status, mut usage) = (0, unsafe { std::mem::zeroed::<libc::rusage>() });
    // SAFETY: both pointers are to live values of the types wait4 writes.
    let pid = unsafe { libc::wait4(child.id() as i32, &mut status, 0, &mut usage) };
    assert_eq!(pid, child.id() as i32);
    assert!(ExitStatus::from_raw(status).success());
    usage.ru_maxrss / 1024
}

/// Runs each command of an answer as it's written, in `dir`, and counts those that begin with each of
/// `kinds`.
pub fn run_commands<const N: usize>(dir: &TempDir, text: &str, kinds: [&str; N]) -> [usize; N] {
    let bin = std::path::Path::new(env!("CARGO_BIN_EXE_tickwave"));
    let path = std::env::var("PATH").unwrap();
    let path = format!("{}:{path}", bin.parent().unwrap().display());
    let commands = text.lines().filter_map(|l| l.strip_prefix("    tickwave "));
    let mut ran = [0; N];
    for command in commands {
        let mut sh = std::process::Command::new("sh");
        sh.args(["-c", &format!("tickwave {command}")]);
        let out = sh.current_dir(dir).env("PATH", &path).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{command}: {err}");
        let kind = kinds.iter().position(|k| command.starts_with(k));
        ran[kind.unwrap()] += 1;
    }
    assert!(ran.iter().sum::<usize>() > 0, "{text}");
    ran
}

pub fn at(dir: &TempDir, name: &str) -> String {
    dir.path().join(name).to_str().unwrap().to_owned()
}

/// A recording of `channels`, as testdata/look/README.md describes them.
pub fn draw(dir: &TempDir, channels: Value) -> String {
    let path = at(dir, "drawn.tickwave");
    std::fs::write(&path, drawn::recording(&json!({ "channels": channels }))).unwrap();
    path
}

/// A capture of `channels` as a VCD file has them, each a level and its edges in ns.
pub fn dump(dir: &TempDir, channels: &[(&str, bool, Vec<u64>)]) -> String {
    let last = channels.iter().filter_map(|c| c.2.last()).max().unwrap();
    let path = at(dir, "drawn.vcd");
    std::fs::write(&path, vcd(channels, last + 1_000_000)).unwrap();
    path
}

/// The line that has `what`, or none.
pub fn line<'a>(text: &'a str, what: &str) -> Option<&'a str> {
    text.lines().find(|l| l.contains(what))
}

/// A line's edges as its levels are set.
pub struct Wire {
    pub level: bool,
    pub edges: Vec<u64>,
}

impl Wire {
    pub fn new(level: bool) -> Self {
        let edges = Vec::new();
        Self { level, edges }
    }

    pub fn set(&mut self, at: u64, level: bool) {
        if level != self.level {
            self.edges.push(at);
            self.level = level;
        }
    }
}

/// I2C's two lines at 100 kHz: each message's bytes, each with whether it's acknowledged.
pub fn i2c(messages: &[&[(u8, bool)]]) -> [Wire; 2] {
    i2c_joined(messages, |_| false)
}

/// `i2c`, where message `k` ends with a repeated START in place of a STOP if `joined(k)`.
pub fn i2c_joined(messages: &[&[(u8, bool)]], joined: impl Fn(usize) -> bool) -> [Wire; 2] {
    let (mut scl, mut sda) = (Wire::new(true), Wire::new(true));
    let mut t = 1_000_000;
    for (k, message) in messages.iter().enumerate() {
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
        sda.set(t + 1000, joined(k));
        scl.set(t + 5000, true);
        t += 10_000;
        if !joined(k) {
            sda.set(t, true);
            t += 390_000;
        }
    }
    [scl, sda]
}
