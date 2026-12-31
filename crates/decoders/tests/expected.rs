//! Each reference decoder's output on the committed fixtures, held against its expected output in
//! `tests/expected/`, one file a decoder named by its major, output version and state version: a
//! change of output, or of the state it writes at a checkpoint, without a raise of that version
//! fails (DECODING.md, "Writing a decoder").
//!
//! `TICKWAVE_EXPECTED=write` writes the files again, and removes a decoder's files of other
//! versions. It refuses to write over a file of the same versions whose content differs, which
//! `TICKWAVE_EXPECTED=overwrite` allows. `TICKWAVE_FIXTURES=write` writes the synthetic fixtures in
//! `testdata/decoders/` again.

#[path = "../examples/canon/mod.rs"]
mod canon;
mod common;

use common::can_wire::{self, classic, fd};
use common::i2c_wire::{self, Bus, SCL, SDA};
use common::spi_wire;
use common::uart_wire::{Format, N81, Sender, from_tick};
use common::{
    T, Wires, ap_read, ap_write, bits, cjtag_wire, dp_read, jtag_wire, tickwave_file, wires,
};
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_decode::record::{self, Options};
use escapement_tickwave_decode::{HostOptions, Span, Tick};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_format::decode_record as rec;
use escapement_tickwave_view::{Cache, Recording};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The decoders these tests hold to what is expected. `crates/external` runs them too, with each in
/// a WASM module.
#[allow(dead_code, reason = "there, its own stands for this one")]
pub fn decoders() -> Registry {
    registry()
}

/// A fixture and the analyses run over it.
struct Case {
    name: &'static str,
    /// From the workspace's root.
    fixture: &'static str,
    recipe: &'static str,
    /// The units of work between the record's checkpoints, so each chain that takes checkpoints
    /// takes several.
    spacing: u64,
}

const CASES: &[Case] = &[
    Case {
        name: "identify-swd",
        fixture: "web/fixtures/identify-swd.tickwave",
        recipe: r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = { accesses = { analysis = "adi" } }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "clock"
decoder = "clock"
version = 1
inputs = { clock = "SWCLK" }
"#,
        spacing: 1 << 12,
    },
    Case {
        name: "identify-jtag",
        fixture: "web/fixtures/identify-jtag.tickwave",
        recipe: r#"
[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
inputs = { TCK = "TCK", TMS = "TMS", TDI = "TDI" }

[[decode]]
id = "clock"
decoder = "clock"
version = 1
inputs = { clock = "TCK" }
"#,
        spacing: 1 << 12,
    },
    Case {
        name: "jtag-dap",
        fixture: "testdata/decoders/jtag-dap.tickwave",
        recipe: r#"
[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
inputs = { TCK = "TCK", TMS = "TMS", TDI = "TDI", TDO = "TDO" }
settings = { chain = [4, 6] }

[[decode]]
id = "dp"
decoder = "jtag-dp"
version = 1
inputs = { scans = { analysis = "jtag" } }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "dp" } }

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = { accesses = { analysis = "adi" } }
"#,
        spacing: 1 << 6,
    },
    Case {
        name: "cjtag",
        fixture: "testdata/decoders/cjtag.tickwave",
        recipe: r#"
[[decode]]
id = "cjtag"
decoder = "cjtag"
version = 1
inputs = { TCKC = "TCKC", TMSC = "TMSC" }

[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
inputs = { clocks = { analysis = "cjtag" } }
settings = { chain = [4] }
"#,
        spacing: 1 << 6,
    },
    Case {
        name: "swd-wait-runs",
        fixture: "testdata/decoders/swd-wait-runs.tickwave",
        recipe: r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#,
        spacing: 1 << 6,
    },
    Case {
        name: "uart",
        fixture: "testdata/decoders/uart.tickwave",
        recipe: r#"
[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }

[[decode]]
id = "tx-measured"
decoder = "uart"
version = 1
inputs = { line = "TX" }
settings = { measure = true }

[[decode]]
id = "rx"
decoder = "uart"
version = 1
inputs = { line = "RX" }
settings = { baud = 57600, data = 7, parity = "odd", stop = "2", inverted = true }
"#,
        spacing: 1 << 6,
    },
    Case {
        name: "can",
        fixture: "testdata/decoders/can.tickwave",
        recipe: r#"
[[decode]]
id = "can"
decoder = "can"
version = 1
inputs = { RX = "CAN" }
"#,
        spacing: 1 << 6,
    },
    Case {
        name: "i2c",
        fixture: "testdata/decoders/i2c.tickwave",
        recipe: r#"
[[decode]]
id = "i2c"
decoder = "i2c"
version = 1
inputs = { SCL = "SCL", SDA = "SDA" }

[[decode]]
id = "i2c-unfiltered"
decoder = "i2c"
version = 1
inputs = { SCL = "SCL", SDA = "SDA" }
settings = { pulse = "0 ns", held = "70 us" }
"#,
        spacing: 1 << 6,
    },
    Case {
        name: "spi",
        fixture: "testdata/decoders/spi.tickwave",
        recipe: r#"
[[decode]]
id = "flash"
decoder = "spi"
version = 1
inputs = { SCK = "SCK", CS = "CS", MOSI = "MOSI", MISO = "MISO", IO2 = "IO2", IO3 = "IO3" }

[[decode]]
id = "flash-commands"
decoder = "spi"
version = 1
inputs = { SCK = "SCK", CS = "CS", MOSI = "MOSI", MISO = "MISO", IO2 = "IO2", IO3 = "IO3" }
settings = { together = "flash commands" }

[[decode]]
id = "no-select"
decoder = "spi"
version = 1
inputs = { SCK = "SCK", MOSI = "MOSI" }
settings = { mode = "3" }
"#,
        spacing: 1 << 6,
    },
    Case {
        name: "smbus",
        fixture: "testdata/decoders/smbus.tickwave",
        recipe: r#"
[[decode]]
id = "smbus-i2c"
decoder = "i2c"
version = 1
inputs = { SCL = "SCL", SDA = "SDA" }

[[decode]]
id = "smbus"
decoder = "smbus"
version = 1
inputs = { transfers = { analysis = "smbus-i2c" } }

[[decode]]
id = "smbus-told"
decoder = "smbus"
version = 1
inputs = { transfers = { analysis = "smbus-i2c" } }
settings = { pec = "listed", pec_devices = [0x0B], blocks = "listed", block_commands = [0x0B20] }
"#,
        spacing: 1 << 6,
    },
    Case {
        name: "flash",
        fixture: "testdata/decoders/flash.tickwave",
        recipe: r#"
[[decode]]
id = "flash-spi"
decoder = "spi"
version = 1
inputs = { SCK = "SCK", CS = "CS", MOSI = "MOSI", MISO = "MISO", IO2 = "IO2", IO3 = "IO3" }
settings = { together = "flash commands" }

[[decode]]
id = "flash"
decoder = "flash"
version = 1
inputs = { transactions = { analysis = "flash-spi" } }
"#,
        spacing: 1 << 6,
    },
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn expected_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../decoders/tests/expected")
}

/// The first 4 bytes of `bytes`' SHA-256, as 8 hex digits.
fn short(bytes: &[u8]) -> String {
    let d = Sha256::digest(bytes);
    format!("{:02x}{:02x}{:02x}{:02x}", d[0], d[1], d[2], d[3])
}

/// One analysis of a case as it decoded.
struct Section {
    case: &'static str,
    fixture: &'static str,
    content_id: String,
    analysis: String,
    /// Each item rendered by name, with its kind's name, in canonical order.
    lines: Vec<(String, String)>,
    /// The state its decoder wrote at each of its chain's checkpoints: where, and the bytes.
    states: Vec<(i64, Vec<u8>)>,
}

impl Section {
    /// The rendering's digest: every line and a newline after each.
    fn digest(&self) -> String {
        let mut h = Sha256::new();
        for (_, l) in &self.lines {
            h.update(l.as_bytes());
            h.update(b"\n");
        }
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    fn hashes(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|(_, l)| short(l.as_bytes()))
            .collect()
    }

    fn states(&self) -> Vec<String> {
        (self.states.iter())
            .map(|(at, s)| format!("{at} {} {}", s.len(), short(s)))
            .collect()
    }

    fn write(&self, out: &mut String) {
        let _ = writeln!(out, "\ncase {} analysis {}", self.case, self.analysis);
        let _ = writeln!(out, "fixture {} {}", self.fixture, self.content_id);
        let _ = writeln!(out, "items {} sha256 {}", self.lines.len(), self.digest());
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for (k, _) in &self.lines {
            *kinds.entry(k).or_default() += 1;
        }
        for (k, n) in kinds {
            let _ = writeln!(out, "kind {k} {n}");
        }
        let _ = writeln!(out, "hashes");
        for row in self.hashes().chunks(8) {
            let _ = writeln!(out, "{}", row.join(" "));
        }
        let _ = writeln!(out, "checkpoints {}", self.states.len());
        for s in self.states() {
            let _ = writeln!(out, "{s}");
        }
    }
}

/// A decoder's version stamps.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Stamp {
    decoder: String,
    major: u32,
    output: u32,
    state: u32,
}

impl Stamp {
    fn file(&self) -> String {
        format!(
            "{}.{}.o{}.s{}.txt",
            self.decoder, self.major, self.output, self.state
        )
    }
}

/// Every case decoded: each analysis's section, by its decoder's stamps.
fn decoded() -> BTreeMap<Stamp, Vec<Section>> {
    let reg = crate::decoders();
    let all = [Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }];
    let mut out: BTreeMap<Stamp, Vec<Section>> = BTreeMap::new();
    for case in CASES {
        let path = root().join(case.fixture);
        let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap());
        let content_id = rec.content_id().expect("a finished fixture").to_string();
        let recipe = Recipe::parse(case.recipe).unwrap();
        let mut bound = (recipe.bind(&reg, &rec, &all, HostOptions::default()))
            .unwrap_or_else(|e| panic!("{}: {e}", case.name));
        while bound.host.step().unwrap() {}
        let mut options = Options::default();
        options.spacing = case.spacing;
        let written = record::write_with(&rec, &recipe, &reg, options).unwrap();
        let states = checkpoint_states(&written);
        let h = &bound.host;
        for b in &bound.analyses {
            let def = h.definition(b.id);
            let stamp = Stamp {
                decoder: def.name.to_string(),
                major: def.version,
                output: def.output,
                state: def.state,
            };
            let analysis = h.name(b.id).to_owned();
            let section = Section {
                case: case.name,
                fixture: case.fixture,
                content_id: content_id.clone(),
                lines: canon::lines(h, b.id, h.bound(b.id).map(|u| u.analysis)),
                states: states.get(&analysis).cloned().unwrap_or_default(),
                analysis,
            };
            out.entry(stamp).or_default().push(section);
        }
    }
    out
}

/// The state each analysis's decoder wrote at each of its chain's checkpoints in `written`, by
/// the analysis's id.
fn checkpoint_states(written: &record::Written) -> BTreeMap<String, Vec<(i64, Vec<u8>)>> {
    let head = &written.head.analyses;
    let root_of = |mut k: usize| {
        for _ in 0..head.len() {
            let up = head[k].inputs.iter().find_map(|(_, i)| match i {
                rec::Input::Analysis(u) => Some(*u as usize),
                rec::Input::Channel(_) => None,
            });
            match up {
                Some(u) => k = u,
                None => break,
            }
        }
        k
    };
    let mut out: BTreeMap<String, Vec<(i64, Vec<u8>)>> = BTreeMap::new();
    for chain in &written.chains {
        // A checkpoint holds the chain's analyses in the head's order.
        let members: Vec<usize> = (0..head.len())
            .filter(|&k| root_of(k) == chain.wire as usize)
            .collect();
        for (at, _, bytes) in &chain.checkpoints {
            let cut = rec::decode_checkpoint(bytes, *at).unwrap();
            assert_eq!(cut.analyses.len(), members.len());
            for (k, state) in members.iter().zip(cut.analyses) {
                (out.entry(head[*k].id.clone()).or_default()).push((*at, state.decoder));
            }
        }
    }
    out
}

/// A decoder's expected output, as the file holds it.
fn file_text(stamp: &Stamp, sections: &[Section]) -> String {
    let mut out = format!(
        "# The expected output of decoder {} on the committed fixtures, written by\n\
         # TICKWAVE_EXPECTED=write cargo test -p escapement-tickwave-decoders --features recipe \
         --test expected\n\
         decoder {} major {} output {} state {}\n",
        stamp.decoder, stamp.decoder, stamp.major, stamp.output, stamp.state
    );
    for s in sections {
        s.write(&mut out);
    }
    out
}

/// A section as an expected file holds it.
#[derive(Default)]
struct Held {
    fixture: String,
    items: String,
    hashes: Vec<String>,
    states: Vec<String>,
}

fn parse(text: &str) -> BTreeMap<(String, String), Held> {
    let mut out: BTreeMap<(String, String), Held> = BTreeMap::new();
    let mut at: Option<(String, String)> = None;
    let mut in_hashes = false;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("case ") {
            let (case, analysis) = rest.split_once(" analysis ").unwrap_or((rest, ""));
            let key = (case.to_owned(), analysis.to_owned());
            out.insert(key.clone(), Held::default());
            at = Some(key);
            in_hashes = false;
            continue;
        }
        let Some(held) = at.as_ref().and_then(|k| out.get_mut(k)) else {
            continue;
        };
        if let Some(f) = line.strip_prefix("fixture ") {
            held.fixture = f.to_owned();
        } else if line.starts_with("items ") {
            held.items = line.to_owned();
        } else if line == "hashes" {
            in_hashes = true;
        } else if line.starts_with("checkpoints ") {
            in_hashes = false;
        } else if in_hashes {
            held.hashes.extend(line.split(' ').map(str::to_owned));
        } else if !line.starts_with("kind ") && !line.is_empty() {
            held.states.push(line.to_owned());
        }
    }
    out
}

/// What makes `ours` differ from `text`, the expected file of the same versions.
fn differences(stamp: &Stamp, text: &str, ours: &[Section]) -> Vec<String> {
    let held = parse(text);
    let name = stamp.file();
    let mut out = vec![];
    for s in ours {
        let key = (s.case.to_owned(), s.analysis.clone());
        let Some(h) = held.get(&key) else {
            out.push(format!(
                "{name}: case {} analysis {} has no expected output: the cases changed; write it \
                 with TICKWAVE_EXPECTED=overwrite",
                s.case, s.analysis
            ));
            continue;
        };
        if h.fixture != format!("{} {}", s.fixture, s.content_id) {
            out.push(format!(
                "{name}: case {}: the fixture changed ({} now): regenerate with \
                 TICKWAVE_EXPECTED=overwrite",
                s.case, s.content_id
            ));
            continue;
        }
        let ours_items = format!("items {} sha256 {}", s.lines.len(), s.digest());
        if h.items != ours_items {
            let hashes = s.hashes();
            let first = (0..hashes.len().max(h.hashes.len()))
                .find(|&k| hashes.get(k) != h.hashes.get(k))
                .unwrap_or(0);
            let what = match s.lines.get(first) {
                Some((_, line)) => format!(
                    "first differing item {}, item {first} of {}; this run renders it as\n  {line}",
                    line.split(' ').next().unwrap_or("?"),
                    s.lines.len()
                ),
                None => format!(
                    "this run has {} items where {} were expected",
                    s.lines.len(),
                    h.hashes.len()
                ),
            };
            out.push(format!(
                "{name}: case {} analysis {}: the output changed without a version bump: {what}",
                s.case, s.analysis
            ));
        }
        let states = s.states();
        if h.states != states {
            let first = (0..states.len().max(h.states.len()))
                .find(|&k| states.get(k) != h.states.get(k))
                .unwrap_or(0);
            out.push(format!(
                "{name}: case {} analysis {}: the state at a checkpoint changed without a state \
                 version bump: checkpoint {first}, expected `{}`, this run `{}` (where, length, \
                 digest)",
                s.case,
                s.analysis,
                h.states.get(first).map_or("none", String::as_str),
                states.get(first).map_or("none", String::as_str)
            ));
        }
    }
    for (case, analysis) in held.keys() {
        if !ours
            .iter()
            .any(|s| s.case == case && &s.analysis == analysis)
        {
            out.push(format!(
                "{name}: case {case} analysis {analysis} is no longer decoded: the cases changed; \
                 write it with TICKWAVE_EXPECTED=overwrite"
            ));
        }
    }
    out
}

/// Each file in the expected directory.
fn files() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(expected_dir())
        .map(|d| {
            d.filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter(|n| n.ends_with(".txt"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// The expected files of decoder `decoder`, of any versions.
fn files_of<'a>(names: &'a [String], decoder: &str) -> impl Iterator<Item = &'a String> {
    let prefix = format!("{decoder}.");
    (names.iter()).filter(move |n| {
        n.strip_prefix(&prefix)
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    })
}

/// Each reference decoder's output on the committed fixtures is its expected output, at its
/// versions: unchanged output and state where the versions are, and a file at the versions it
/// states. A decoder the cases don't exercise fails, as does a file of no decoder.
#[test]
fn each_decoders_output_is_its_expected_output_at_its_versions() {
    let mode = std::env::var("TICKWAVE_EXPECTED").unwrap_or_default();
    let (write, overwrite) = match mode.as_str() {
        "" => (false, false),
        "write" => (true, false),
        "overwrite" => (true, true),
        other => panic!("TICKWAVE_EXPECTED={other}: write or overwrite"),
    };
    let decoded = decoded();
    let names = files();
    let mut problems = vec![];
    for entry in &crate::decoders().decoders {
        let d = entry.definition();
        if !decoded.keys().any(|s| s.decoder == d.name.as_ref()) {
            problems.push(format!(
                "decoder {}: no case exercises it; give it a fixture",
                d.name
            ));
        }
    }
    // A file of a decoder the cases no longer run, or of versions it no longer has.
    for name in &names {
        let current = decoded.keys().any(|s| s.file() == *name);
        let decoder = decoded
            .keys()
            .any(|s| files_of(&names, &s.decoder).any(|n| n == name));
        if !current && !(write && decoder) {
            match write {
                true => std::fs::remove_file(expected_dir().join(name)).unwrap(),
                false => problems.push(format!(
                    "{name}: no decoder of these cases has these versions: regenerate with \
                     TICKWAVE_EXPECTED=write, which removes it"
                )),
            }
        }
    }
    for (stamp, sections) in &decoded {
        let name = stamp.file();
        let text = file_text(stamp, sections);
        let path = expected_dir().join(&name);
        let held = std::fs::read_to_string(&path).ok();
        if write {
            match held {
                Some(h) if h != text && !overwrite => problems.push(format!(
                    "{name}: refusing to write over it: the versions are the same and the \
                     content differs. Raise the decoder's version where its output or state \
                     changed; TICKWAVE_EXPECTED=overwrite writes over it where neither did. {}",
                    differences(stamp, &h, sections).join("; ")
                )),
                _ => {
                    std::fs::create_dir_all(expected_dir()).unwrap();
                    std::fs::write(&path, &text).unwrap();
                    for other in files_of(&names, &stamp.decoder).filter(|n| **n != name) {
                        std::fs::remove_file(expected_dir().join(other)).unwrap();
                    }
                }
            }
            continue;
        }
        match held {
            Some(h) if h == text => {}
            Some(h) => {
                let named = differences(stamp, &h, sections);
                // A file that differs fails, though no rule above names how.
                if named.is_empty() {
                    problems.push(format!(
                        "{name}: differs from this run's output: regenerate with \
                         TICKWAVE_EXPECTED=overwrite where no output or state changed"
                    ));
                }
                problems.extend(named);
            }
            None => match files_of(&names, &stamp.decoder).next() {
                Some(other) => problems.push(format!(
                    "{name}: the versions changed ({other} holds the last expected output): \
                     regenerate with TICKWAVE_EXPECTED=write"
                )),
                None => problems.push(format!(
                    "{name}: no expected output: write it with TICKWAVE_EXPECTED=write"
                )),
            },
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// Writes the synthetic fixtures where `TICKWAVE_FIXTURES=write`, from the tests' encoders: a JTAG
/// wire of a DAP's accesses through JTAG-DP at a 1 µs period, two cJTAG OScan1 sessions at a
/// third of the encoder's rate, SWD's runs of WAITs at a 1 µs period, two UART lines at 115,200 and
/// 57,600 baud, an I2C bus at 400 kHz, a CAN bus at 500 kbit/s and 2 Mbit/s, an SPI bus at 1 MHz, a
/// serial flash at 10 MHz, and an SMBus at 100 kHz. Each is long enough for a decode record's pass to read it in several steps, so
/// the record takes checkpoints between them.
#[test]
fn the_synthetic_fixtures_are_written_on_request() {
    if std::env::var("TICKWAVE_FIXTURES").as_deref() != Ok("write") {
        return;
    }
    let dir = root().join("testdata/decoders");
    std::fs::create_dir_all(&dir).unwrap();
    let mut dap = jtag_wire::dap_session_then(jtag_wire::memory_read);
    for (t, _) in &mut dap.clocks {
        *t *= 10;
    }
    dap.period *= 10;
    dap.end *= 10;
    let jtag = tickwave_file(&dap.wires(), &["TCK", "TMS", "TDI", "TDO"]);
    std::fs::write(dir.join("jtag-dap.tickwave"), jtag).unwrap();
    let (mut cjtag, _) = cjtag_wire::synth_with(&[], 2);
    for l in &mut cjtag.lines {
        for e in &mut l.edges {
            *e *= 3;
        }
    }
    cjtag.end *= 3;
    let cjtag = tickwave_file(&cjtag, &["TCKC", "TMSC"]);
    std::fs::write(dir.join("cjtag.tickwave"), cjtag).unwrap();
    let (b, _) = bits(&wait_runs());
    let swd = tickwave_file(&wires(&b, 1000), &["SWCLK", "SWDIO"]);
    std::fs::write(dir.join("swd-wait-runs.tickwave"), swd).unwrap();
    let uart = tickwave_file(&uart_lines(), &["TX", "RX"]);
    std::fs::write(dir.join("uart.tickwave"), uart).unwrap();
    let i2c = tickwave_file(&i2c_bus(), &["SCL", "SDA"]);
    std::fs::write(dir.join("i2c.tickwave"), i2c).unwrap();
    let can = tickwave_file(&can_bus(), &["CAN"]);
    std::fs::write(dir.join("can.tickwave"), can).unwrap();
    let names = ["SCK", "CS", "MOSI", "MISO", "IO2", "IO3"];
    let spi = tickwave_file(&spi_bus(), &names);
    std::fs::write(dir.join("spi.tickwave"), spi).unwrap();
    let flash = tickwave_file(&flash_bus(), &names);
    std::fs::write(dir.join("flash.tickwave"), flash).unwrap();
    let smbus = tickwave_file(&smbus(), &["SCL", "SDA"]);
    std::fs::write(dir.join("smbus.tickwave"), smbus).unwrap();
}

/// A CAN bus: a frame the recording starts in, classic and FD frames of either identifier and a
/// remote one, one an error flag ends, an overload flag, one no node acknowledges, one a gap cuts,
/// frames of many lengths, and one the recording ends in.
fn can_bus() -> Wires {
    let mut bus = can_wire::Bus::new([2000.0, 500.0], 1.0);
    let extended = |f| can_wire::Sent {
        extended: true,
        id: 0x18DA_F110,
        ..f
    };
    let hello = classic(0x123, b"hello");
    bus.send(&hello);
    bus.send(&extended(classic(0, &[0x3E, 0x00])));
    bus.send(&can_wire::Sent {
        remote: true,
        dlc: 4,
        ..classic(0x7FF, &[])
    });
    bus.send(&fd(0x0F0, &[0; 24]));
    bus.send(&extended(fd(
        0,
        b"sixty-four bytes of text, sent at the data rate in one FD frame.",
    )));
    bus.broken(&hello, 31, 8.0);
    // An overload flag comes at a pause's first bit or its second.
    bus.send(&hello);
    bus.at -= 2.0 * bus.bit[0];
    bus.hold(false, 6.0);
    bus.idle(11.0);
    bus.bits(&hello.bits(false).0);
    bus.idle(20.0);
    let gap = bus.now() + 60_000;
    bus.send(&hello);
    bus.idle(12.0);
    for (k, n) in can_wire::FD_LENGTHS.into_iter().enumerate() {
        let data: Vec<u8> = (0..n).map(|i| (i * 37 + k) as u8).collect();
        bus.send(&fd(0x200 + k as u32, &data));
        bus.send(&classic(0x300 + k as u32, &data[..n.min(8)]));
    }
    bus.send(&hello);
    // From inside the first frame to inside the last.
    let mut wires = from_tick(&bus.wires(-40.0), 9_000);
    let start = gap - 9_000;
    wires.lines[0].gaps.push(Span {
        start,
        end: start + 5_000,
    });
    wires
}

/// SWD's runs of WAITs: one the recording starts in, one of three retried OK, one ended by a FAULT,
/// one not retried, one of 40 that a checkpoint falls inside, and one the recording ends in.
fn wait_runs() -> Vec<T> {
    let (read, write) = (ap_read(0xC, 0), ap_write(0x4, 0x2000_0000));
    let wait = |t: T| T { ack: 2, ..t };
    let dpidr = dp_read(0x0, 0x0BC1_1477);
    let idr = ap_read(0xC, 0x2477_0011);
    let mut ts = vec![wait(read), idr, dpidr];
    ts.extend([wait(read); 3]);
    ts.extend([idr, wait(write), T { ack: 4, ..write }, wait(read), dpidr]);
    ts.extend([wait(read); 40]);
    ts.extend([idr, dpidr, wait(read), wait(read)]);
    ts
}

/// Text enough for a record of a line that sends it to take a checkpoint.
const LONGER: &str = "adc=1234 temp 23.5 ok\r\nAT+CGMI error: 0x00FF [INFO] up 17:04:31, idle\r\n";

/// Two UART lines. TX, 8N1: text the recording starts inside a byte of, back to back, so each is
/// marked until the line idles; more text; a break from inside a byte; a glitch; a gap in a byte;
/// longer text; and a byte the recording ends in. RX, 7O2 and inverted: text, a wrong parity bit, a
/// framing error, longer text, and a break the recording ends in.
fn uart_lines() -> Wires {
    let bit = 1e9 / 115_200.0;
    let mut tx = Sender::new(N81, bit, 0.0);
    tx.text("already sending ");
    tx.idle(20.0);
    tx.text("boot ok\r\n\x1b[0m");
    tx.unstopped(0x0F, false);
    tx.hold(false, 30.0);
    tx.idle(2.0);
    tx.text("after a break");
    tx.idle(12.0);
    tx.hold(false, 0.3);
    tx.idle(15.0);
    tx.text("gap");
    let in_byte = (tx.at - 5.0 * bit) as Tick;
    tx.idle(3.0);
    tx.text("then idle");
    tx.idle(10.0);
    tx.text(&LONGER.repeat(3));
    tx.idle(10.0);
    // A byte above ASCII, one of ones to the end, and one the recording ends in.
    [0xE9, 0xFF, 0x55].into_iter().for_each(|b| tx.byte(b));
    // Inside the fourth data bit of the first byte.
    let mut wires = from_tick(&tx.wires(-4.0), (4.5 * bit) as Tick);
    let start = in_byte - (4.5 * bit) as Tick;
    wires.lines[0].gaps.push(Span {
        start,
        end: start + 50_000,
    });

    let f = Format {
        data: 7,
        parity: "odd",
        stop: "2",
        inverted: true,
        ..N81
    };
    let mut rx = Sender::new(f, 2.0 * bit, 12.0);
    rx.text("ack");
    rx.idle(4.0);
    rx.unstopped(b'?'.into(), true);
    rx.idle(2.0);
    rx.unstopped(b'!'.into(), false);
    rx.hold(false, 1.0);
    rx.idle(1.0);
    rx.text("doubtful");
    rx.idle(12.0);
    rx.text("proven");
    rx.idle(12.0);
    rx.text(LONGER);
    rx.hold(false, 1.0);
    wires.lines.append(&mut rx.wires(0.0).lines);
    wires
}

/// An I2C bus. The recording starts inside a read, which shows nothing. Then a memory's text, its
/// place written first; a sensor that holds the clock; an address nobody answers; a byte refused; a
/// 10-bit address written and read; a general call; a START byte before an address; a transfer of no
/// byte; one that a STOP cuts in a byte; chatter as SCL rises and a glitch on SDA; a byte a gap cuts;
/// longer text; and a write whose clock is held as the recording ends.
fn i2c_bus() -> Wires {
    let mut b = Bus::new(5_000, 625);
    let read = |b: &mut Bus, address: u8, bytes: &[u8]| {
        b.start();
        b.address(address, true);
        let (last, rest) = bytes.split_last().unwrap();
        b.bytes(rest);
        b.byte(*last, false);
    };
    let write = |b: &mut Bus, address: u8, bytes: &[u8]| {
        b.start();
        b.address(address, false);
        b.bytes(bytes);
    };
    read(&mut b, 0x50, b"unseen");
    let from = b.at - 40 * 625;
    b.stop();

    write(&mut b, 0x50, &[0x00]);
    read(&mut b, 0x50, b"tickwave\r\n");
    b.stop();
    write(&mut b, 0x48, &[0x01]);
    b.hold = 80_000;
    read(&mut b, 0x48, &[0x19, 0x80]);
    b.stop();
    b.start();
    b.byte(0x2C << 1, false);
    b.stop();
    write(&mut b, 0x50, &[0x10]);
    b.byte(0xEE, false);
    b.stop();
    b.start();
    b.bytes(&[0b1111_0100, 0xA5, 0x07]);
    read(&mut b, 0b111_1010, &[0x12, 0x34]);
    b.stop();
    write(&mut b, 0x00, &[0x06]);
    b.stop();
    b.start();
    b.byte(0x01, false);
    write(&mut b, 0x50, &[]);
    b.stop();
    b.start();
    b.stop();
    write(&mut b, 0x50, &[0x20]);
    b.bits(&[1, 0, 1]);
    b.stop();
    let at = b.at;
    write(&mut b, 0x50, &[0x30, 0x31]);
    b.stop();
    // SCL's rise in the address's third bit, and SDA high as SCL is in its first.
    for k in 0..3 {
        b.pulse(SCL, at + 11 * 625 + 1_250 + 15 * k, 5);
    }
    b.pulse(SDA, at + 2 * 625 + 1_250 + 600, 40);
    write(&mut b, 0x50, &[0x40]);
    let gap = b.at + 9_000;
    b.bytes(&[0x41, 0x42]);
    b.stop();
    write(&mut b, 0x50, &[0x00]);
    read(&mut b, 0x50, LONGER.repeat(3).as_bytes());
    b.stop();
    write(&mut b, 0x50, &[0x50]);
    b.bits(&[0, 1]);

    let mut w = i2c_wire::from_tick(&b.wires(60_000), from);
    for l in &mut w.lines {
        let start = gap - from;
        let end = start + 30_000;
        l.gaps.push(Span { start, end });
    }
    w
}

/// An SPI flash on four data lines, in mode 0. The recording starts inside a transaction. Then its
/// JEDEC ID, a select with no clock, its status, text read on one line and on four, twice, a byte
/// that the select's end cuts, a clock that pauses inside a byte, one too short, bytes that a gap
/// cuts, a page written on four lines, longer text, and a read that the recording ends in.
fn spi_bus() -> Wires {
    let mut b = spi_wire::Bus::new(0, 5_000, 500);
    b.answers = 60;
    let reads = |b: &mut spi_wire::Bus, text: &[u8]| {
        b.select();
        b.bytes(&[0x03, 0x00, 0x10, 0x00]);
        text.iter().for_each(|&v| b.byte(0, v));
    };
    reads(&mut b, b"unseen");
    let from = b.at - 30 * 500;
    b.release();

    b.select();
    b.byte(0x9F, 0);
    [0xEF, 0x40, 0x18].iter().for_each(|&v| b.byte(0, v));
    b.release();
    b.select();
    b.release();
    b.select();
    b.byte(0x05, 0);
    b.byte(0, 0x02);
    b.release();
    reads(&mut b, b"tickwave\r\n");
    b.release();
    // A quad output read, its dummy clocks on no line of its own, then a quad I/O read.
    b.select();
    b.bytes(&[0x6B, 0x00, 0x10, 0x00, 0x00]);
    b"tickwave\r\n".iter().for_each(|&v| b.wide(4, v, true));
    b.release();
    b.select();
    b.byte(0xEB, 0);
    [0x00, 0x10, 0x00, 0xF0, 0, 0]
        .iter()
        .for_each(|&v| b.wide(4, v, false));
    b"tickwave\r\n".iter().for_each(|&v| b.wide(4, v, true));
    b.release();
    b.select();
    b.byte(0x9F, 0);
    b.part(8, 0..3, 0, 0xEF);
    b.release();
    for hold in [4_000, -300] {
        b.select();
        b.byte(0x03, 0);
        b.part(8, 0..5, 0x3C, 0);
        b.hold = hold;
        b.part(8, 5..8, 0x3C, 0);
        b.release();
    }
    reads(&mut b, b"cut");
    let gap = b.at - 12 * 500 + 130;
    b.release();
    b.select();
    b.bytes(&[0x32, 0x00, 0x20, 0x00]);
    b"written".iter().for_each(|&v| b.wide(4, v, false));
    b.release();
    reads(&mut b, LONGER.repeat(3).as_bytes());
    b.release();
    b.select();
    b.bytes(&[0x03, 0x00]);
    b.part(8, 0..4, 0x20, 0);

    let mut w = i2c_wire::from_tick(&b.wires(700), from);
    w.lines.truncate(6);
    for l in &mut w.lines {
        let start = gap - from;
        let end = start + 3_000;
        l.gaps.push(Span { start, end });
    }
    w
}

/// A serial flash that is told to erase and to write: released from power-down; its JEDEC ID and its
/// SFDP; an erase and what the status says until it's done; a page written past its end; another with
/// no Write Enable; what was written read on one line, long, and on four; an erase whose select ends
/// late; a read while the status said busy; 4-byte addresses; and a write that the recording ends in.
fn flash_bus() -> Wires {
    const TEXT: &[u8] = b"The flash keeps this line of text over the page's end.";
    let mut b = spi_wire::Bus::new(0, 1_000, 50);
    let sends = |b: &mut spi_wire::Bus, out: &[u8], back: &[u8]| {
        b.select();
        b.bytes(out);
        back.iter().for_each(|&v| b.byte(0, v));
        b.release();
    };
    let polls = |b: &mut spi_wire::Bus, busy: usize, every: Tick| {
        for k in 0..=busy {
            b.wait(every);
            sends(b, &[0x05], &[if k < busy { 0x03 } else { 0x00 }]);
        }
    };
    let program = |at: [u8; 3], text: &[u8]| [&[0x02][..], &at, text].concat();
    sends(&mut b, &[0xAB], &[]);
    b.wait(10_000);
    sends(&mut b, &[0x9F], &[0xEF, 0x40, 0x18]);
    sends(&mut b, &[0x5A, 0, 0, 0, 0], b"SFDP\x06\x01\x00\xFF");
    sends(&mut b, &[0x06], &[]);
    sends(&mut b, &[0x20, 0x01, 0x2F, 0x00], &[]);
    polls(&mut b, 4, 30_000);
    sends(&mut b, &[0x06], &[]);
    sends(&mut b, &program([0x01, 0x2F, 0xE0], TEXT), &[]);
    polls(&mut b, 2, 12_000);
    sends(&mut b, &program([0x01, 0x30, 0x00], b"Not enabled"), &[]);
    let longer = LONGER.repeat(2);
    sends(&mut b, &[0x03, 0x01, 0x2F, 0x00], longer.as_bytes());
    b.select();
    b.bytes(&[0x6B, 0x01, 0x2F, 0x00, 0x00]);
    TEXT[32..].iter().for_each(|&v| b.wide(4, v, true));
    b.release();
    sends(&mut b, &[0x06], &[]);
    b.select();
    b.bytes(&[0xD8, 0x02, 0x00, 0x00]);
    b.part(8, 0..3, 0xA0, 0);
    b.release();
    sends(&mut b, &[0xD8, 0x02, 0x00, 0x00], &[]);
    b.wait(5_000);
    sends(&mut b, &[0x05], &[0x03]);
    sends(&mut b, &[0x03, 0x01, 0x2F, 0x00], &[0xFF; 4]);
    polls(&mut b, 0, 40_000);
    sends(&mut b, &[0xB7], &[]);
    sends(&mut b, &[0x0B, 0x01, 0x02, 0x03, 0x04, 0x00], b"four");
    sends(&mut b, &[0x06], &[]);
    b.select();
    b.bytes(&[0x02, 0x01, 0x02, 0x03, 0x04, b'c', b'u']);
    b.part(8, 0..4, u32::from(b't'), 0);
    let mut w = b.wires(70);
    w.lines.truncate(6);
    w
}

/// An SMBus. Its battery (0x0B) sends packet error codes and its sensor (0x48) none. The recording
/// starts inside a read of the battery's, so the read half shows alone. Then the battery's charge, a
/// word, and its name, a block; a byte written to the sensor; a wrong code; a command refused; an
/// address nobody answers; a Quick Command; an alert, its answer, and its answer once nobody has one; a
/// notification to the host; what's no protocol's; a battery that stretches the clock for too long in
/// a byte and in the message; a time-out, after which the controller stops; the bus left free with no
/// STOP; each other protocol once; the battery's words again, to be long enough; and a read that the
/// recording ends in.
fn smbus() -> Wires {
    const BATTERY: u8 = 0x0B;
    const SENSOR: u8 = 0x48;
    let mut b = Bus::new(50_000, 2_500);
    // The code of all that's sent, by the table-free form of 6.4.1.3.
    fn code(bytes: &[u8]) -> u8 {
        let shift = |c: u8| c << 1 ^ if c & 0x80 != 0 { 7 } else { 0 };
        (bytes.iter()).fold(0, |c, b| (0..8).fold(c ^ b, |c, _| shift(c)))
    }
    let write = |b: &mut Bus, address: u8, bytes: &[u8]| {
        b.start();
        b.address(address, false);
        b.bytes(bytes);
    };
    let read = |b: &mut Bus, address: u8, bytes: &[u8]| {
        b.start();
        b.address(address, true);
        let (last, rest) = bytes.split_last().unwrap();
        b.bytes(rest);
        b.byte(*last, false);
    };
    // The battery's command `command`, and `bytes` with their code.
    let ask = |b: &mut Bus, command: u8, bytes: &[u8]| {
        let (w, r) = (BATTERY << 1, BATTERY << 1 | 1);
        let sum = code(&[&[w, command, r], bytes].concat());
        write(b, BATTERY, &[command]);
        read(b, BATTERY, &[bytes, &[sum]].concat());
        b.stop();
    };
    write(&mut b, BATTERY, &[0x09]);
    let from = b.at - 3 * 2_500;
    read(&mut b, BATTERY, &[0x10, 0x2F, 0x33]);
    b.stop();

    ask(&mut b, 0x0D, &[0x5F, 0x00]);
    ask(&mut b, 0x20, b"\x08tickwave");
    write(&mut b, SENSOR, &[0x01, 0x60]);
    b.stop();
    write(&mut b, BATTERY, &[0x0D]);
    read(&mut b, BATTERY, &[0x5F, 0x00, 0x42]);
    b.stop();
    write(&mut b, SENSOR, &[]);
    b.byte(0x99, false);
    b.stop();
    b.start();
    b.byte(0x2C << 1, false);
    b.stop();
    write(&mut b, 0x30, &[]);
    b.stop();
    read(&mut b, 0x0C, &[SENSOR << 1 | 1]);
    b.stop();
    b.start();
    b.byte(0x0C << 1 | 1, false);
    b.stop();
    write(&mut b, 0x08, &[SENSOR << 1, 0x34, 0x12]);
    b.stop();
    write(&mut b, SENSOR, &[1, 2, 3, 4, 5, 6, 7]);
    b.stop();
    // 11 ms in the command, and as much again before and inside the data.
    b.start();
    b.address(SENSOR, false);
    b.hold = 11_100_000;
    b.byte(0x02, true);
    b.hold = 9_000_000;
    b.start();
    b.address(SENSOR, true);
    b.hold = 7_000_000;
    b.byte(0x19, true);
    b.byte(0x80, false);
    b.stop();
    write(&mut b, SENSOR, &[0x01]);
    b.hold = 27_000_000;
    b.byte(0x60, true);
    b.stop();
    // SCL held low, and then both lines high for 80 us before the next message.
    write(&mut b, SENSOR, &[0x03]);
    b.put(SDA, true, 1_000);
    b.at += 60_000;
    b.put(SCL, true, 0);
    b.at += 80_000;
    read(&mut b, SENSOR, &[0x19]);
    b.stop();

    write(&mut b, SENSOR, &[0x05]);
    b.stop();
    write(&mut b, SENSOR, &[0x04, 0x34, 0x12]);
    b.stop();
    write(&mut b, SENSOR, &[0x06]);
    read(&mut b, SENSOR, &[0x07]);
    b.stop();
    write(&mut b, SENSOR, &[0x07, 0x34, 0x12]);
    read(&mut b, SENSOR, &[0x78, 0x56]);
    b.stop();
    write(&mut b, SENSOR, &[0x08, 0x44, 0x33, 0x22, 0x11]);
    b.stop();
    write(&mut b, SENSOR, &[0x08]);
    read(&mut b, SENSOR, &[0x44, 0x33, 0x22, 0x11]);
    b.stop();
    write(&mut b, SENSOR, &[0x09, 8, 7, 6, 5, 4, 3, 2, 1]);
    b.stop();
    write(&mut b, SENSOR, &[0x09]);
    read(&mut b, SENSOR, &[8, 7, 6, 5, 4, 3, 2, 1]);
    b.stop();
    write(&mut b, SENSOR, &[0x0A, 3, 0x41, 0x42, 0x43]);
    b.stop();
    write(&mut b, SENSOR, &[0x0A, 2, 0x41, 0x42]);
    read(&mut b, SENSOR, &[1, 0xE9]);
    b.stop();
    // The address resolution protocol's first command, whose code is always there.
    write(&mut b, 0x61, &[0x01, code(&[0xC2, 0x01])]);
    b.stop();
    for k in 0..12 {
        ask(&mut b, 0x09, &[0x10 + k, 0x2F]);
        ask(&mut b, 0x0A, &[0xF0 - k, 0xFF]);
    }
    write(&mut b, BATTERY, &[0x0D]);
    b.start();
    b.address(BATTERY, true);
    b.bits(&[0, 1, 0]);
    i2c_wire::from_tick(&b.wires(1_000), from)
}
