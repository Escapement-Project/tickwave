//! Small recordings and writers for the instruction-count benches in `benches/`, each one
//! pattern that has cost a round of measurement on full-size captures: a query over verge's
//! layout, statistics that sum each sample, markers by range, a block whose edge step shrinks
//! late, a long idle span, a snapshot with marker lines pending, repair of a cut file, and edges
//! read back from lines that toggle at irregular times.
//!
//! A recording is written once into the directory a bench names (its `CARGO_TARGET_TMPDIR`) and
//! read from there after, so only the first run pays for writing it, under Valgrind.
//!
//! The bench crate's layout here (`declaration`, `edges`, `codes`, `marker`) is also what view's
//! `synth` example and egui's demo write. The `seek_budget` example's SWD and cJTAG wires, and the
//! decode and contract benches' cJTAG, UART, I2C and SPI, come from here too.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, Exact, IntCoding,
    SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Bundle, Finish, WriteOptions, Writer};

/// The source's clock, 96 MHz: the bench crate's own. Verge's energy stream runs at 150 MHz.
pub const CLOCK_HZ: u64 = 96_000_000;
/// Samples a second in the bench crate's layout.
pub const RATE: u64 = 100_000;
/// DIO0's channel.
pub const DIO0: usize = 4;

/// The bench crate's layout, with V and I samples, a range flag, `under_range` and DIO lanes, as
/// verge's energy captures have when they record DIO pins: V and I u32 codes in mV and nA, a sample
/// every `period` ticks; their product P; `range`, `under_range` and DIO0 to DIO3. The finest
/// overview level by the recorder's rule.
pub fn declaration(period: Ratio) -> Declaration {
    let timebase = Ratio::integer(CLOCK_HZ).unwrap();
    let int = |den| AnalogCoding::Int(IntCoding::new(32, false).with_scale(Exact::new(1, den)));
    let analog = |name: &str, unit: &str, coding| {
        DeclaredChannel::new(
            name.into(),
            DeclaredKind::analog(unit.into(), period, coding).with_significant(Some(4)),
        )
        .with_source_name(name.to_lowercase())
    };
    let digital = |name: &str| {
        DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
            .with_source_name(name.to_lowercase())
    };
    let ticks = period.num() as f64 / period.den() as f64;
    Declaration::new(
        timebase,
        vec![
            analog("V", "V", int(1000)),
            analog("I", "A", int(1_000_000_000)),
            digital("range"),
            digital("under_range"),
            digital("DIO0"),
            digital("DIO1"),
            digital("DIO2"),
            digital("DIO3"),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("verge-energy".into()),
            timebase,
        )],
    )
    .with_derived(vec![Derived::multiply("P", "W", "I", "V")])
    .with_overview_shift(((1024.0 * ticks).log2().round() as u8).min(24))
}

/// The digital channels' edges in second `s`, in order: (tick, channel).
pub fn edges(s: u64) -> Vec<(i64, usize)> {
    let second = (s * CLOCK_HZ) as i64;
    let mut out = Vec::new();
    let mut every = |channel: usize, period: u64, width: u64| {
        let mut t = 0;
        while t < CLOCK_HZ {
            out.push((second + t as i64, channel));
            out.push((second + (t + width) as i64, channel));
            t += period;
        }
    };
    // DIO0 a 10 Hz square wave, DIO1 1 Hz, DIO2 a 1 ms pulse every 250 ms.
    every(4, CLOCK_HZ / 10, CLOCK_HZ / 20);
    every(5, CLOCK_HZ, CLOCK_HZ / 2);
    every(6, CLOCK_HZ / 4, CLOCK_HZ / 1000);
    // range: high for 7 s of every 13; under_range a 1 ms pulse every 3 s; DIO3 every 30 s.
    if s.is_multiple_of(13) || s % 13 == 7 {
        out.push((second, 2));
    }
    if s % 3 == 1 {
        out.push((second + 1000, 3));
        out.push((second + 1000 + CLOCK_HZ as i64 / 1000, 3));
    }
    if s % 30 == 29 {
        out.push((second + CLOCK_HZ as i64 / 2, 7));
    }
    out.sort();
    out
}

/// The xorshift state `codes` steps, before the first sample.
pub const NOISE: u64 = 0x2545_f491_4f6c_dd1d;

/// The V and I codes of a sample in second `s`, the xorshift `noise` stepped once: about 3.3 V with
/// a few mV of noise, and 1 to 50 mA in steps every 5 s with a few µA of noise.
pub fn codes(s: u64, noise: &mut u64) -> (u64, u64) {
    let x = noise;
    *x ^= *x << 13;
    *x ^= *x >> 7;
    *x ^= *x << 17;
    let step = (s / 5) % 10;
    (
        3300 - step + (*x & 7),
        1_000_000 + step * 5_000_000 + ((*x >> 8) & 0xfff),
    )
}

/// A marker line as verge writes one, `number` from 1.
pub fn marker(number: u64, start: i64) -> serde_json::Map<String, serde_json::Value> {
    let serde_json::Value::Object(m) = serde_json::json!({
        "id": format!("marker/{number}"),
        "kind": "marker",
        "start": start,
        "label": format!("Marker {number}"),
        "values": {"number": number.to_string()},
    }) else {
        unreachable!("an object")
    };
    m
}

/// A writer of the bench crate's layout, its runs begun at tick 0, and what it has written so far.
pub struct Synth {
    pub writer: Writer,
    pub file: Vec<u8>,
    period: Ratio,
    rate: u64,
    pairs: u64,
    noise: u64,
    markers: u64,
}

impl Synth {
    /// `rate` samples a second, one every `period` ticks, at zstd `level`.
    pub fn new(period: Ratio, rate: u64, level: i32) -> Self {
        Self::declared(declaration(period), period, rate, level)
    }

    /// `new`'s, with `declaration`, the bench crate's layout at that `period` changed as a caller
    /// needs.
    pub fn declared(declaration: Declaration, period: Ratio, rate: u64, level: i32) -> Self {
        let mut writer =
            Writer::new(declaration, WriteOptions::default().with_level(level)).unwrap();
        let file = writer.take_output();
        writer.run(0, 0, 0).unwrap();
        writer.run(1, 0, 0).unwrap();
        Self {
            writer,
            file,
            period,
            rate,
            pairs: 0,
            noise: NOISE,
            markers: 0,
        }
    }

    /// Second `s`'s samples, its edges where `with_edges`, `markers` markers spread over it,
    /// and the flush at its end.
    pub fn second(&mut self, s: u64, with_edges: bool, markers: u64) {
        let mut due = if with_edges { edges(s) } else { Vec::new() }
            .into_iter()
            .peekable();
        for _ in 0..self.rate {
            self.pair(s, &mut due);
        }
        let w = &mut self.writer;
        for (t, c) in due {
            w.edge(c, t).unwrap();
        }
        for j in 0..markers {
            self.markers += 1;
            let start = (s * CLOCK_HZ + j * CLOCK_HZ / markers) as i64;
            w.annotation("verge", marker(self.markers, start)).unwrap();
        }
        w.flush(((s + 1) * CLOCK_HZ) as i64).unwrap();
        self.file.extend(w.take_output());
    }

    /// The first `n` samples of second `s`, with its edges up to the last of them where
    /// `with_edges`, as a recorder's batch: no flush.
    pub fn batch(&mut self, s: u64, n: u64, with_edges: bool) {
        let mut due = if with_edges { edges(s) } else { Vec::new() }
            .into_iter()
            .peekable();
        for _ in 0..n {
            self.pair(s, &mut due);
        }
        self.file.extend(self.writer.take_output());
    }

    /// The next sample of second `s`, after the edges in `due` up to its tick.
    fn pair(&mut self, s: u64, due: &mut std::iter::Peekable<std::vec::IntoIter<(i64, usize)>>) {
        let w = &mut self.writer;
        let tick = (u128::from(self.pairs) * u128::from(self.period.num())
            / u128::from(self.period.den())) as i64;
        while let Some(&(t, c)) = due.peek()
            && t <= tick
        {
            w.edge(c, t).unwrap();
            due.next();
        }
        let (mv, na) = codes(s, &mut self.noise);
        w.sample(0, mv).unwrap();
        w.sample(1, na).unwrap();
        self.pairs += 1;
    }

    /// The whole file, finished `seconds` in.
    pub fn finish(self, seconds: u64) -> Vec<u8> {
        self.finish_bundled(seconds, Some(Bundle::generated("bench".into())))
    }

    /// The whole file, finished `seconds` in, `bundle` in it.
    pub fn finish_bundled(mut self, seconds: u64, bundle: Option<Bundle>) -> Vec<u8> {
        let length = (seconds * CLOCK_HZ) as i64;
        let finish = Finish::default().with_bundle(bundle);
        let finished = self.writer.finish(length, &[length; 6], finish).unwrap();
        self.file.extend(finished.tail);
        self.file
    }
}

/// A hand-written file naming the recording `id` that overlays `traces`, channels by name in the
/// overlay's order, in one row on `scale`, `shared` or `own`.
pub fn overlay_sidecar(id: &str, scale: &str, traces: &[&str]) -> String {
    let traces: Vec<String> = (traces.iter())
        .map(|n| format!("{{ channel = \"{n}\" }}"))
        .collect();
    format!(
        "format = \"tickwave-annotations/1.2\"\nrecording_id = \"{id}\"\n\n\
         [[overlay]]\nscale = \"{scale}\"\ntraces = [{}]\n",
        traces.join(", ")
    )
}

/// A hand-written file naming the recording `id` that holds the most `[[persistence]]` tables a
/// file may, 64, over the bench crate's layout: four shapes in turn. An edge's anchor with a span
/// in times, a paint filter and two digital and two analog traces on their own scales; a kind's
/// anchor with a digital trace and a coloured analog one; a clock decoder's item anchor over an
/// annotation's span; and five traces, two of one channel under two anchors and a dashed fifth
/// analog one.
pub fn persistence_sidecar(id: &str) -> String {
    let mut toml = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[role]]\nname = \"probe\"\n\n[[decode]]\nid = \"clk\"\ndecoder = \"clock\"\n\
         version = 1\ninputs = {{ clock = \"DIO0\" }}\n\n\
         [[annotation]]\nid = \"m1\"\nstart = \"100 ms\"\nend = \"200 ms\"\n"
    );
    for k in 0..64 {
        let shape = match k % 4 {
            0 => {
                "anchor = \"DIO0:rise\"\naround = \"-1us..4us\"\nspan = \"100ms..900ms\"\n\
                  paint = { channel = \"DIO1\", role = \"probe\" }\nscale = \"own\"\n\
                  traces = [{ channel = \"DIO0\" }, { channel = \"DIO1\" }, { channel = \"V\" }, \
                  { channel = \"I\" }]\n"
            }
            1 => {
                "anchor = \"#mark\"\naround = \"0s..10us\"\n\
                  traces = [{ channel = \"DIO2\" }, { channel = \"V\", colour = [\"#d9480f\", \
                  \"#ff8a50\"] }]\n"
            }
            2 => {
                "anchor = \"clk/clock\"\naround = \"-2us..2us\"\nspan = \"@m1\"\n\
                  traces = [{ channel = \"DIO0\", series = \"verge\" }]\n"
            }
            _ => {
                "anchor = \"DIO0:fall\"\naround = \"-500ns..500ns\"\nscale = \"own\"\n\
                  traces = [{ channel = \"DIO0\" }, { channel = \"DIO0\", anchor = \"DIO0:rise\" }, \
                  { channel = \"V\" }, { channel = \"I\" }, { channel = \"P\", dash = [3, 1] }]\n"
            }
        };
        toml.push_str(&format!(
            "\n[[persistence]]\nid = \"t{k}\"\nlabel = \"Table {k}\"\n{shape}"
        ));
    }
    toml
}

/// A recording of analog channels in volts at 1 MHz, a sample a tick, `channels` giving each its
/// name and how many of its codes make a volt. Each of `runs` starts at its tick after that many
/// samples lost, with channel k's codes the run's `k`th, taken a sample of each channel in turn.
/// The recording ends with the last run.
pub fn analog_file(channels: &[(&str, i64)], runs: &[(i64, u64, &[&[u64]])]) -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let declared = (channels.iter())
        .map(|&(name, per)| {
            let coding =
                AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, per)));
            let kind = DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), coding);
            DeclaredChannel::new(name.into(), kind)
        })
        .collect();
    let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    let d = Declaration::new(timebase, declared, vec![source]);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    for &(tick, lost, codes) in runs {
        for c in 0..channels.len() {
            w.run(c, tick, lost).unwrap();
        }
        for k in 0..codes[0].len() {
            for (c, codes) in codes.iter().enumerate() {
                w.sample(c, codes[k]).unwrap();
            }
        }
    }
    let mut out = w.take_output();
    let (tick, _, codes) = runs[runs.len() - 1];
    let length = tick + codes[0].len() as i64;
    out.extend(w.finish(length, &[], Finish::default()).unwrap().tail);
    out
}

/// A sidecar for the bench crate's layout naming the recording `id`: two roles, probe and target,
/// target dashed 2 and 1, painting I and DIO0 to DIO3 over four spans from 4.2 s to 5.9 s.
fn painted(id: &str) -> String {
    let mut toml = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n\
         [[role]]\nname = \"probe\"\ncolour = \"#00c800\"\nweight = 1\n\n\
         [[role]]\nname = \"target\"\ndash = [2, 1]\n\n"
    );
    let ms = CLOCK_HZ / 1000;
    for (i, (from, to, role)) in [
        (4200, 4600, "probe"),
        (4800, 5200, "target"),
        (5300, 5500, "probe"),
        (5600, 5900, "target"),
    ]
    .into_iter()
    .enumerate()
    {
        toml.push_str(&format!(
            "[[annotation]]\nid = \"p{i}\"\nstart = {}\nend = {}\n\
             channels = [\"I\", \"DIO0\", \"DIO1\", \"DIO2\", \"DIO3\"]\npaint = \"{role}\"\n\n",
            from * ms,
            to * ms
        ));
    }
    toml
}

/// Flood's spans: back to back, each `FLOOD_SPAN` ticks, from tick 0.
pub const FLOOD_SPANS: i64 = 20_000;
pub const FLOOD_SPAN: i64 = 1600;

/// A sidecar naming the recording `id`, its hand-written file holding `FLOOD_SPANS` labelled spans
/// back to back over the first third of a second, each narrower than a point of a lane a few
/// thousand points wide over the second, then four that stand alone: points at 0.5 s, 0.8 s and
/// 0.99 s, and a span from 0.6 s to 0.64 s.
fn flood(id: &str) -> String {
    let mut toml = format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n");
    let mut note = |id: &str, start: i64, end: Option<i64>| {
        let end = end.map_or(String::new(), |e| format!("end = {e}\n"));
        toml.push_str(&format!(
            "\n[[annotation]]\nid = \"{id}\"\nstart = {start}\n{end}label = \"{id}\"\n"
        ));
    };
    for k in 0..FLOOD_SPANS {
        note(&format!("f{k}"), k * FLOOD_SPAN, Some((k + 1) * FLOOD_SPAN));
    }
    let ms = CLOCK_HZ as i64 / 1000;
    note("p1", 500 * ms, None);
    note("s1", 600 * ms, Some(640 * ms));
    note("p2", 800 * ms, None);
    note("p3", 990 * ms, None);
    toml
}

/// The recordings the benches read.
#[derive(Clone, Copy, Debug)]
pub enum Capture {
    /// The bench crate's layout, 10 s at 100k samples a second, `edges`'s edges, a marker a second.
    Verge,
    /// The same, 2 s, with a sample of V and I every 937.5 ticks, 102,400 a second: a grid of half
    /// ticks, so a window's statistics sum each sample one by one rather than taking the
    /// overview's buckets.
    HalfTicks,
    /// 36 s at 1,000 samples a second and 1,000 markers a second: 36,000 markers.
    Markers,
    /// 10 s at 1,000 samples a second and 1,000 markers a second, cut to its first 60 % of bytes.
    CutMarkers,
    /// 1 s at 1,000 samples a second, DIO0 an edge every 96 ticks: a million edges, a 500 kHz
    /// clock. DIO0's finest level is 2^13, the converter's rule's for it (about 64 edges a
    /// bucket), where a live recorder would give it the recording's.
    Clock,
    /// `Verge` with no markers and a sidecar bundled that paints I and the DIO lanes in two
    /// roles, one dashed, over four spans from 4.2 s to 5.9 s.
    Painted,
    /// `Verge` with no markers and a sidecar bundled that overlays V, I and P in one row, each on
    /// its own scale.
    Overlaid,
    /// 1 s at 1,000 samples a second, no markers, and a sidecar bundled whose hand-written file
    /// holds `flood`'s 20,004 annotations: 20,000 narrow spans back to back, then four alone.
    Flood,
    /// SWD on SWCLK and SWDIO at 1 GHz, built like the web's swd-long fixture: SELECT, CSW and
    /// TAR written, then `SWD_READS` transfers from tick 10. But every transfer is a read of DRW,
    /// 48 bits, on a steady bit of `SWD_PERIOD` ticks: no RDBUFF pairs, no wandering clock.
    SwdLong,
    /// D0 alone of `stamps`, at `LINES_HZ`: a million edges at intervals of 1 to 127 ticks.
    Irregular,
    /// D0 to D7 of `stamps`, at `LINES_HZ`: about 4.5 million edges, D0's at every timestamp and
    /// most timestamps holding edges of several lines.
    Shared,
    /// D0 alone at `LINES_HZ`, a clock with jitter: `jittered_edges`, in blocks of 32 KiB
    /// decoded: 46 of them.
    Jittered,
    /// `persist`'s clock and its ringing, at `LINES_HZ`: D0 the first `PERSIST_EDGES` of
    /// `jittered_edges`, 10,000 rises; and A in volts, a sample every 4 ticks, 0.5 V while D0 is
    /// low and 3.3 V while high, ringing for 12 ticks after each edge.
    Persist,
}

/// How many of `jittered_edges` `Capture::Persist` takes.
pub const PERSIST_EDGES: usize = 20_000;

/// `Capture::Persist`'s recording.
fn persist() -> Vec<u8> {
    let edges = &jittered_edges()[..PERSIST_EDGES];
    let timebase = Ratio::integer(LINES_HZ).unwrap();
    let coding = AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, 1000)));
    let channels = vec![
        DeclaredChannel::new("D0".into(), DeclaredKind::digital(false))
            .with_source_name("d0".into()),
        DeclaredChannel::new(
            "A".into(),
            DeclaredKind::analog("V".into(), Ratio::integer(4).unwrap(), coding),
        )
        .with_source_name("a".into()),
    ];
    let source = SourceHeader::new(SourceFormat::Other("bench".into()), timebase);
    let d = Declaration::new(timebase, channels, vec![source]).with_overview_shift(12);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    let mut file = w.take_output();
    w.run(1, 0, 0).unwrap();
    let length = edges[edges.len() - 1] + 10;
    let mut next = 0;
    for t in (0..length).step_by(4) {
        while edges.get(next).is_some_and(|&e| e <= t) {
            w.edge(0, edges[next]).unwrap();
            next += 1;
        }
        // In mV: the level, and a ring after the last edge, over it after a rise and under it
        // after a fall.
        let high = next % 2 == 1;
        let since = next.checked_sub(1).map_or(i64::MAX, |k| t - edges[k]);
        let ring = (12 - since).max(0) * 40 * if since % 8 < 4 { 1 } else { -1 };
        let mv = if high { 3300 } else { 500 } + if high { ring } else { -ring };
        w.sample(1, mv as u64).unwrap();
    }
    while let Some(&e) = edges.get(next) {
        w.edge(0, e).unwrap();
        next += 1;
    }
    file.extend(w.take_output());
    file.extend(w.finish(length, &[length], Finish::default()).unwrap().tail);
    file
}

/// Irregular's and Shared's timebase: 1 GHz.
pub const LINES_HZ: u64 = 1_000_000_000;
/// How many timestamps `stamps` draws.
pub const STAMPS: usize = 1_000_000;
/// Shared's lines.
pub const SHARED_LINES: usize = 8;

/// splitmix64's next output from `state`.
pub fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// `STAMPS` timestamps from a fixed seed, each 1 to 127 ticks after the one before (the first
/// after tick 0), uniformly, with the lines that toggle at each: bit `c` for D`c`, D0 at every
/// one and each of D1 to D7 with probability 1/2.
pub fn stamps() -> Vec<(i64, u8)> {
    let mut state = 0x2026_1201;
    let mut t = 0;
    (0..STAMPS)
        .map(|_| {
            let x = splitmix64(&mut state);
            t += 1 + ((x >> 8) % 127) as i64;
            (t, x as u8 | 1)
        })
        .collect()
}

/// How many edges `jittered_edges` gives: more than a span's periods hold at once.
pub const JITTERED_EDGES: usize = 1_500_000;

/// `JITTERED_EDGES` edges from a fixed seed, each 12 to 15 ticks after the one before (the first
/// after tick 0), uniformly: periods of 24 to 30 ticks, seven of them.
pub fn jittered_edges() -> Vec<i64> {
    let mut state = 0x2026_1207;
    let mut t = 0;
    (0..JITTERED_EDGES)
        .map(|_| {
            t += 12 + (splitmix64(&mut state) >> 8) as i64 % 4;
            t
        })
        .collect()
}

/// D0 to D`lines - 1`'s edges in `stamps`, each line's in order.
pub fn lines_of(stamps: &[(i64, u8)], lines: usize) -> Vec<Vec<i64>> {
    (0..lines)
        .map(|c| {
            (stamps.iter())
                .filter(|s| s.1 >> c & 1 == 1)
                .map(|s| s.0)
                .collect()
        })
        .collect()
}

/// Clock's DIO0: an edge every 96 ticks through its second.
pub fn clock_edges() -> impl Iterator<Item = i64> {
    (0..CLOCK_HZ as i64 / 96).map(|k| k * 96)
}

/// Digital lines `names` of one source at `hz`, each low at its start, the finest overview level
/// 2^`shift` ticks.
pub fn digital_declaration(names: &[&str], hz: u64, source: &str, shift: u8) -> Declaration {
    let timebase = Ratio::integer(hz).unwrap();
    Declaration::new(
        timebase,
        (names.iter())
            .map(|&name| {
                DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
                    .with_source_name(name.to_lowercase())
            })
            .collect(),
        vec![SourceHeader::new(
            SourceFormat::Other(source.into()),
            timebase,
        )],
    )
    .with_overview_shift(shift)
}

/// A finished recording of `lines`' edges, a line a channel of `declaration`, ending at `end`.
/// The edges go in by tick, a lower channel's first at one tick, each new tick promised first so
/// a block closes once it reaches its target.
pub fn digital_file(declaration: Declaration, lines: &[Vec<i64>], end: i64) -> Vec<u8> {
    digital_file_with(declaration, lines, end, WriteOptions::default())
}

/// `digital_file`, written with `options`.
pub fn digital_file_with(
    declaration: Declaration,
    lines: &[Vec<i64>],
    end: i64,
    options: WriteOptions,
) -> Vec<u8> {
    let mut w = Writer::new(declaration, options).unwrap();
    let mut file = w.take_output();
    let mut next = vec![0; lines.len()];
    let mut promised = i64::MIN;
    while let Some((t, c)) = (0..lines.len())
        .filter_map(|c| Some((*lines[c].get(next[c])?, c)))
        .min()
    {
        if t > promised {
            w.promise(t).unwrap();
            promised = t;
        }
        w.edge(c, t).unwrap();
        next[c] += 1;
    }
    file.extend(w.take_output());
    file.extend(
        &w.finish(end, &vec![end; lines.len()], Finish::default())
            .unwrap()
            .tail,
    );
    file
}

/// D0 to D`lines - 1` of `stamps` at `LINES_HZ`, ending 10 ticks after the last timestamp. The
/// finest overview level holds about 64 of D0's edges a bucket, as the converter's rule has it.
fn stamps_file(lines: usize) -> Vec<u8> {
    let stamps = stamps();
    let names: Vec<String> = (0..lines).map(|c| format!("D{c}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let end = stamps.last().map_or(0, |s| s.0) + 10;
    let d = digital_declaration(&names, LINES_HZ, "bench", 12);
    digital_file(d, &lines_of(&stamps, lines), end)
}

/// SwdLong's reads of DRW.
pub const SWD_READS: u32 = 4000;
/// SwdLong's ticks a bit: SWD at 4 MHz, at 1 GHz.
pub const SWD_PERIOD: i64 = 250;
/// SwdLong's bits before its first read: the three writes and the idle before them.
pub const SWD_BEFORE: i64 = 8 + 3 * 48;

/// An SWD transfer's bits, one turnaround cycle and an OK acknowledge, then two idle bits: 48 in
/// all.
fn swd_transfer(bits: &mut Vec<bool>, ap: bool, read: bool, addr: u32, data: u32) {
    let (a2, a3) = (addr & 4 != 0, addr & 8 != 0);
    let parity = ap ^ read ^ a2 ^ a3;
    bits.extend([true, ap, read, a2, a3, parity, false, true]);
    bits.extend([true, true, false, false]);
    if !read {
        bits.push(true);
    }
    bits.extend((0..32).map(|k| data >> k & 1 == 1));
    bits.push(data.count_ones() % 2 == 1);
    if read {
        bits.push(true);
    }
    bits.extend([false, false]);
}

/// The bits of SWD writing SELECT, CSW and TAR, then reading DRW `reads` times, idle before and
/// after.
fn swd_bits(reads: u32) -> Vec<bool> {
    let mut bits = vec![false; 8];
    swd_transfer(&mut bits, false, false, 0x8, 0);
    swd_transfer(&mut bits, true, false, 0x0, 0x2300_0012);
    swd_transfer(&mut bits, true, false, 0x4, 0x2000_0000);
    for k in 0..reads {
        swd_transfer(&mut bits, true, true, 0xC, k.wrapping_mul(2_654_435_761));
    }
    bits.extend([false; 8]);
    bits
}

/// SwdLong's SWCLK and SWDIO edges, and its end: `swd_bits` a bit every `SWD_PERIOD` ticks from
/// tick 10, SWDIO set at a bit's start and SWCLK rising halfway through it and falling at its end.
pub fn swd_long_lines() -> ([Vec<i64>; 2], i64) {
    let mut lines = [Vec::new(), Vec::new()];
    let mut level = false;
    let bits = swd_bits(SWD_READS);
    for (k, &b) in bits.iter().enumerate() {
        let at = 10 + k as i64 * SWD_PERIOD;
        if b != level {
            lines[1].push(at);
            level = b;
        }
        lines[0].extend([at + SWD_PERIOD / 2, at + SWD_PERIOD]);
    }
    (lines, 10 + (bits.len() as i64 + 1) * SWD_PERIOD)
}

fn swd_long() -> Vec<u8> {
    let (lines, end) = swd_long_lines();
    let d = digital_declaration(&["SWCLK", "SWDIO"], 1_000_000_000, "swd", 6);
    digital_file(d, &lines, end)
}

/// `swd_wires`'s timebase: a bit every 4 ticks is SWD at 10 MHz.
pub const SWD_WIRES_HZ: u64 = 40_000_000;

/// SWD on SWCLK and SWDIO, a bit every 4 ticks from tick 8: a line reset, DPIDR read, SELECT, CSW
/// and TAR written, then DRW to `transfers` transfers in all, every third a read. Their edges,
/// SWDIO set at a bit's start and SWCLK rising halfway through it and falling at its end, and the
/// end, 8 ticks after the last bit.
pub fn swd_wires(transfers: u32) -> ([Vec<i64>; 2], i64) {
    let mut bits = vec![true; 60];
    bits.extend([false; 8]);
    swd_transfer(&mut bits, false, true, 0x0, 0x2ba0_1477);
    swd_transfer(&mut bits, false, false, 0x8, 0);
    swd_transfer(&mut bits, true, false, 0x0, 0x2300_0012);
    swd_transfer(&mut bits, true, false, 0x4, 0x2000_0000);
    for k in 4..transfers {
        let data = k.wrapping_mul(2_654_435_761);
        swd_transfer(&mut bits, true, k % 3 == 0, 0xC, data);
    }
    let mut lines = [Vec::new(), Vec::new()];
    let mut level = false;
    for (k, &b) in bits.iter().enumerate() {
        let at = 8 + k as i64 * 4;
        if b != level {
            lines[1].push(at);
            level = b;
        }
        lines[0].extend([at + 2, at + 4]);
    }
    (lines, 16 + bits.len() as i64 * 4)
}

/// `cjtag_wires`'s timebase: a bit every 50 ticks is 20 MHz.
pub const CJTAG_WIRES_HZ: u64 = 1_000_000_000;

/// TCKC and TMSC as the cJTAG tests build them: TMSC changes with TCKC low, and an escape toggles
/// it with TCKC high.
struct Cjtag {
    t: i64,
    line: bool,
    edges: [Vec<i64>; 2],
}

impl Cjtag {
    fn line_to(&mut self, v: bool) {
        if self.line != v {
            self.edges[1].push(self.t);
            self.line = v;
        }
    }

    fn bit(&mut self, value: bool, toggles: usize) {
        self.t += 10;
        self.line_to(value);
        self.t += 15;
        self.edges[0].push(self.t);
        for _ in 0..toggles {
            self.t += 2;
            let v = !self.line;
            self.line_to(v);
        }
        self.t += 25 - 2 * toggles as i64;
        self.edges[0].push(self.t);
    }

    fn tms(&mut self, seq: &[u8]) {
        for &b in seq {
            self.bit(b == 1, 0);
        }
    }

    fn oscan1(&mut self, tms: bool, tdi: bool, tdo: bool) {
        self.bit(!tdi, 0);
        self.bit(tms, 0);
        self.bit(tdo, 0);
    }

    fn check(&mut self) {
        for _ in 0..4 {
            self.bit(false, 0);
        }
    }
}

/// A DR scan from Run-Test/Idle shifting `n` bits, back to Run-Test/Idle; zero-bit for 0.
fn dr_scan(n: u32) -> Vec<u8> {
    if n == 0 {
        return vec![1, 0, 1, 1, 0];
    }
    let mut v = vec![1, 0, 0];
    v.extend(std::iter::repeat_n(0, n as usize - 1));
    v.extend([1, 1, 0]);
    v
}

fn command(opcode: u8, operand: u8) -> Vec<u8> {
    let mut v = dr_scan(u32::from(opcode));
    v.extend(dr_scan(u32::from(operand)));
    v
}

/// cJTAG on TCKC and TMSC at 20 MHz from tick 1,000: the probe's activation into OScan1, then JTAG
/// clocks as Scan Packets, `scans` DR scans of a 36-bit width, as the project's captures hold, 43
/// packets each. Their edges, and the end, 100 ticks after the last.
pub fn cjtag_wires(scans: u64) -> ([Vec<i64>; 2], i64) {
    let mut g = Cjtag {
        t: 1_000,
        line: false,
        edges: Default::default(),
    };
    g.bit(true, 10);
    let mut jscan = vec![1, 1, 1, 1, 1, 0];
    jscan.extend([1, 0, 1, 1, 0, 1, 0, 1, 1, 0]);
    jscan.extend(dr_scan(1));
    jscan.extend(command(1, 1));
    jscan.extend(command(3, 9));
    g.tms(&jscan);
    g.check();
    for (opcode, operand) in [(0, 4), (7, 0), (0, 1)] {
        for b in command(opcode, operand) {
            g.oscan1(b == 1, false, true);
        }
        g.oscan1(false, false, true);
        g.check();
    }
    // From Run-Test/Idle, where the activation leaves the TAPC: in the Advanced Protocol,
    // Test-Logic-Reset would bring back the Standard Protocol.
    for &b in &[0u8, 0] {
        g.oscan1(b == 1, true, true);
    }
    for k in 0..scans {
        for &b in &[1u8, 0, 0] {
            g.oscan1(b == 1, true, true);
        }
        for i in 0..36 {
            let v = (k * 2_654_435_761) >> (i % 32) & 1 == 1;
            g.oscan1(i == 35, v, !v);
        }
        for &b in &[1u8, 0, 0, 0] {
            g.oscan1(b == 1, true, true);
        }
    }
    let end = g.t + 100;
    (g.edges, end)
}

/// A debug port's accesses over JTAG on TCK, TMS, TDI and TDO, from tick 1,000 at 10 MHz: a reset,
/// APACC in the port's 4-bit IR, then `accesses` scans of 35 bits, reads and writes in turn, each
/// answered OK. Their edges, and the end, 100 ticks after the last.
pub fn jtag_wires(accesses: u64) -> ([Vec<i64>; 4], i64) {
    let mut edges: [Vec<i64>; 4] = Default::default();
    let (mut t, mut level) = (1_000, [false; 4]);
    let mut clock = |tms: bool, tdi: bool, tdo: bool| {
        let mut turn = |line: usize, to: bool, at: i64| {
            if level[line] != to {
                edges[line].push(at);
                level[line] = to;
            }
        };
        turn(1, tms, t);
        turn(2, tdi, t);
        turn(3, tdo, t);
        turn(0, true, t + 50);
        turn(0, false, t + 100);
        t += 100;
    };
    // Test-Logic-Reset, then Shift-IR and APACC, its capture 0b0001, and back to Run-Test/Idle.
    for tms in [1, 1, 1, 1, 1, 0, 1, 1, 0, 0] {
        clock(tms == 1, true, true);
    }
    for k in 0..4 {
        clock(k == 3, 0b1011 >> k & 1 == 1, k == 0);
    }
    clock(true, true, true);
    clock(false, true, true);
    for k in 0..accesses {
        for tms in [1, 0, 0] {
            clock(tms == 1, true, true);
        }
        let data = k.wrapping_mul(2_654_435_761) & 0xFFFF_FFFF;
        let request = data << 3 | (k >> 1 & 3) << 1 | (k & 1);
        let answer = !data << 3 | 0b010;
        for i in 0..35 {
            clock(i == 34, request >> i & 1 == 1, answer >> i & 1 == 1);
        }
        for tms in [1, 0] {
            clock(tms == 1, true, true);
        }
    }
    (edges, t + 100)
}

/// An I2C bus's SCL and SDA, pulled up at tick 1,000, on which a controller reads eight of a device's
/// registers `reads` times: a write of the first one's number and, on a repeated START, a read of
/// eight bytes. SCL is low and high for two `quarter`s each, and SDA changes half of one after SCL
/// falls. Their edges, and the end, a clock after the last.
pub fn i2c_wires(reads: u64, quarter: i64) -> ([Vec<i64>; 2], i64) {
    let (mut scl, mut sda, mut high) = (vec![1_000], vec![1_000], true);
    let mut put = |t: i64, to: bool| {
        if high != to {
            sda.push(t);
            high = to;
        }
    };
    let mut t = 1_000 + 4 * quarter;
    for k in 0..reads {
        let word = k.wrapping_mul(0x9E37_79B9_7F4A_7C15).to_be_bytes();
        for (sends, more) in [
            (&[0xA0, k as u8][..], true),
            (&[&[0xA1], &word[..]].concat(), false),
        ] {
            put(t, false);
            t += 2 * quarter;
            scl.push(t);
            for (n, &byte) in sends.iter().enumerate() {
                // The last byte read isn't acknowledged.
                let nack = !more && n + 1 == sends.len();
                let bits = u16::from(byte) << 1 | u16::from(nack);
                for bit in (0..9).rev() {
                    put(t + quarter / 2, bits >> bit & 1 == 1);
                    scl.extend([t + 2 * quarter, t + 4 * quarter]);
                    t += 4 * quarter;
                }
            }
            // Up for a repeated START, or down for a STOP.
            put(t + quarter / 2, more);
            scl.push(t + 2 * quarter);
            t += 4 * quarter;
        }
        put(t, true);
        t += 4 * quarter;
    }
    ([scl, sda], t)
}

/// An SPI bus's SCK, CS and four data lines in mode 0, on which a controller reads a flash `reads`
/// times: a command and three bytes of address on MOSI, then on MISO 8 bytes, or `quad` a dummy byte
/// and 16 on all four. SCK is low and high for `half` each, and the data changes as it falls. Their
/// edges, each line low before its first, and the end.
pub fn spi_wires(reads: u64, half: i64, quad: bool) -> ([Vec<i64>; 6], i64) {
    let mut edges: [Vec<i64>; 6] = Default::default();
    let mut put = |line: usize, to: bool, t: i64| {
        if (edges[line].len() % 2 == 1) != to {
            edges[line].push(t);
        }
    };
    put(1, true, 500);
    let mut t = 1_000;
    for k in 0..reads {
        let word = |k: u64| k.wrapping_mul(0x9E37_79B9_7F4A_7C15).to_be_bytes();
        let address = word(k ^ 0x55);
        let command = [if quad { 0x6B } else { 0x03 }, address[0], address[1], 0, 0];
        put(1, false, t);
        for byte in &command[..if quad { 5 } else { 4 }] {
            for bit in (0..8).rev() {
                put(2, byte >> bit & 1 == 1, t);
                put(0, true, t + half);
                put(0, false, t + 2 * half);
                t += 2 * half;
            }
        }
        for byte in [word(k), word(!k)]
            .concat()
            .iter()
            .take(if quad { 16 } else { 8 })
        {
            for clock in (0..if quad { 2 } else { 8 }).rev() {
                match quad {
                    true => (0..4).for_each(|n| put(2 + n, byte >> (4 * clock + n) & 1 == 1, t)),
                    false => put(3, byte >> clock & 1 == 1, t),
                }
                put(0, true, t + half);
                put(0, false, t + 2 * half);
                t += 2 * half;
            }
        }
        put(1, true, t + half);
        t += 20 * half;
    }
    (edges, t)
}

impl Capture {
    fn name(self) -> &'static str {
        match self {
            Self::Verge => "verge",
            Self::HalfTicks => "half-ticks",
            Self::Markers => "markers",
            Self::CutMarkers => "cut-markers",
            Self::Clock => "clock",
            Self::Painted => "painted",
            Self::Overlaid => "overlaid",
            Self::Flood => "flood",
            Self::SwdLong => "swd-long",
            Self::Irregular => "irregular",
            Self::Shared => "shared",
            Self::Jittered => "jittered",
            Self::Persist => "persist",
        }
    }

    fn write(self) -> Vec<u8> {
        let whole = |period: Ratio, rate, seconds, with_edges, markers| {
            let mut synth = Synth::new(period, rate, 1);
            for s in 0..seconds {
                synth.second(s, with_edges, markers);
            }
            synth.finish(seconds)
        };
        let every = |ticks| Ratio::integer(ticks).unwrap();
        match self {
            Self::Verge => whole(every(CLOCK_HZ / RATE), RATE, 10, true, 1),
            Self::HalfTicks => whole(Ratio::new(1875, 2).unwrap(), 102_400, 2, true, 1),
            Self::Markers => whole(every(CLOCK_HZ / 1000), 1000, 36, false, 1000),
            Self::CutMarkers => {
                let file = whole(every(CLOCK_HZ / 1000), 1000, 10, false, 1000);
                file[..file.len() * 6 / 10].to_vec()
            }
            Self::Clock => {
                let period = every(CLOCK_HZ / 1000);
                let mut d = declaration(period);
                d.channels[DIO0].overview_shift = Some(13);
                let mut synth = Synth::declared(d, period, 1000, 1);
                for t in clock_edges() {
                    synth.writer.edge(DIO0, t).unwrap();
                }
                synth.second(0, false, 0);
                synth.finish(1)
            }
            Self::Painted | Self::Overlaid => {
                let plain = || {
                    let mut synth = Synth::new(every(CLOCK_HZ / RATE), RATE, 1);
                    for s in 0..10 {
                        synth.second(s, true, 0);
                    }
                    synth
                };
                // The content id is the data's alone: a first file gives the one the sidecar names.
                let first = plain().finish_bundled(10, None);
                let id = Footer::parse_file(&first)
                    .unwrap()
                    .header
                    .content_id
                    .to_string();
                let sidecar = match self {
                    Self::Painted => painted(&id),
                    _ => overlay_sidecar(&id, "own", &["V", "I", "P"]),
                };
                let name = format!("{}.annotations.toml", self.name());
                let files = BTreeMap::from([(name, sidecar)]);
                plain().finish_bundled(10, Some(Bundle::Files(files)))
            }
            Self::Flood => {
                let plain = || {
                    let mut synth = Synth::new(every(CLOCK_HZ / 1000), 1000, 1);
                    synth.second(0, false, 0);
                    synth
                };
                let first = plain().finish_bundled(1, None);
                let id = Footer::parse_file(&first).unwrap().header.content_id;
                let files =
                    BTreeMap::from([("flood.annotations.toml".to_owned(), flood(&id.to_string()))]);
                plain().finish_bundled(1, Some(Bundle::Files(files)))
            }
            Self::SwdLong => swd_long(),
            Self::Irregular => stamps_file(1),
            Self::Shared => stamps_file(SHARED_LINES),
            Self::Jittered => {
                let edges = jittered_edges();
                let end = edges[edges.len() - 1] + 10;
                let d = digital_declaration(&["D0"], LINES_HZ, "bench", 12);
                let options = WriteOptions::default().with_block_bytes(32 << 10);
                digital_file_with(d, &[edges], end, options)
            }
            Self::Persist => persist(),
        }
    }

    /// The recording's path in `dir`, written there first if it isn't.
    pub fn path(self, dir: &str) -> PathBuf {
        let path = Path::new(dir).join(format!("{}.tickwave", self.name()));
        if !path.exists() {
            let partial = path.with_extension("partial");
            std::fs::File::create(&partial)
                .and_then(|mut f| f.write_all(&self.write()))
                .unwrap();
            std::fs::rename(&partial, &path).unwrap();
        }
        path
    }
}

/// The edges of a UART's line, high before the first, that sends each of `bytes` with eight data
/// bits and a stop bit at 115,200 baud, in ticks of a nanosecond, and where it ends, 1 ms after the
/// last. A byte starts at the tick `at` gives it by its place and where the one before it ended.
pub fn uart_edges(bytes: &[u8], at: impl Fn(usize, i64) -> i64) -> (Vec<i64>, i64) {
    let mut edges = vec![];
    let mut end = 0;
    for (k, &b) in bytes.iter().enumerate() {
        let start = at(k, end);
        let place = |bit: i64| start + bit * 1_000_000_000 / 115_200;
        let bits = u16::from(b) << 1 | 1 << 9;
        let mut high = true;
        for bit in 0..10 {
            if (bits >> bit & 1 == 1) != high {
                high = !high;
                edges.push(place(bit));
            }
        }
        end = place(10);
    }
    (edges, end + 1_000_000)
}

/// A log's text, `bytes` long, no two lines alike.
pub fn log_text(bytes: usize) -> Vec<u8> {
    let lines = (0u32..).flat_map(|k| {
        let word = k.wrapping_mul(2_654_435_761);
        format!(
            "[{:>5}.{:03}] read {word:#010x}: ok\r\n",
            k / 8,
            k % 8 * 125
        )
        .into_bytes()
    });
    lines.take(bytes).collect()
}

/// The edges and end of a UART's line that sends `bytes` of a log, the bytes of every other line
/// back to back and the rest 30 us apart, about three and a half bits.
pub fn uart_text(bytes: usize) -> (Vec<i64>, i64) {
    let text = log_text(bytes);
    let spaced: Vec<bool> = (text.iter())
        .scan(0, |line, &b| {
            let now = *line;
            *line += usize::from(b == b'\n');
            Some(now % 2 == 1)
        })
        .collect();
    uart_edges(&text, |k, end| match k {
        0 => 1_000_000,
        _ => end + if spaced[k] { 30_000 } else { 0 },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The persistence bench's sidecar is one the reader keeps whole: 64 tables and no problem.
    #[test]
    fn the_persistence_sidecar_holds_64_tables_the_reader_keeps() {
        use escapement_tickwave_format::annotations::{persistences, resolve};
        let file = Capture::Clock.write();
        let header = Footer::parse_file(&file).unwrap().header;
        let text = persistence_sidecar(&header.content_id.to_string());
        let (kept, problems) = persistences(&text, &[], &header);
        assert_eq!((kept.len(), problems), (64, Vec::<String>::new()));
        assert!(resolve(&text, &[], &header, None).is_ok());
    }

    /// The overlay the egui bench's `overlaid` cases draw is one the reader keeps.
    #[test]
    fn overlaid_declares_v_i_and_p_in_one_row() {
        use std::sync::Arc;

        use escapement_tickwave_view::{Bytes, Cache, Recording};
        let file: Arc<dyn Bytes> = Arc::new(Arc::<[u8]>::from(Capture::Overlaid.write()));
        let recording = Recording::open(file, Cache::new(1 << 20)).unwrap();
        let overlays = recording.overlays().unwrap();
        assert_eq!(overlays.len(), 1);
        assert_eq!(overlays[0].channels().collect::<Vec<_>>(), [0, 1, 8]);
    }

    #[test]
    fn stamps_are_as_documented() {
        let stamps = stamps();
        assert_eq!(stamps.len(), STAMPS);
        let (mut before, mut shortest, mut longest) = (0, i64::MAX, 0);
        let mut toggles = [0; 8];
        for &(t, lines) in &stamps {
            let interval = t - before;
            assert!(
                (1..=127).contains(&interval),
                "an interval of {interval} ticks at {t}"
            );
            (shortest, longest) = (shortest.min(interval), longest.max(interval));
            before = t;
            for (c, n) in toggles.iter_mut().enumerate() {
                *n += usize::from(lines >> c & 1 == 1);
            }
        }
        assert_eq!((shortest, longest), (1, 127), "the intervals' range");
        assert_eq!(toggles[0], STAMPS, "D0 toggles at every timestamp");
        for (c, &n) in toggles.iter().enumerate().skip(1) {
            assert!(
                n.abs_diff(STAMPS / 2) < STAMPS / 100,
                "D{c} toggles at {n} timestamps"
            );
        }
    }
}
