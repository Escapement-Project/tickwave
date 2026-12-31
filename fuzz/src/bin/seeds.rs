//! Writes each fuzz target's seed corpus from the repository's fixtures and testdata:
//! `cargo run --no-default-features --bin seeds -- <repository> <corpus root>`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::Parser;
use escapement_tickwave_format::decode::{Footer, Index};
use escapement_tickwave_format::reader::{Ending, Reader};
use escapement_tickwave_format::verify::verify;
use escapement_tickwave_fuzz::{self as fz, RAW};
use escapement_tickwave_import::convert::{self, Pass, Progress, Settings, Step};
use escapement_tickwave_import::{merge, recording, vcd};

/// Tables as several tools lay them out: digital and analog, sampled and by transitions.
const SHEETS: [(&str, &str); 4] = [
    (
        "transitions",
        "Time [s],Channel 0,D1\n-0.001000000,0,X\n-0.000999980,1,1\n0.125000000,0,0\n",
    ),
    (
        "two-rates",
        "Trigger [s],Time [s],Ch0,Ch1\n-0.0625,0.0000,1.4000,\n-0.0312,0.0313,-0.5,3.1e2\n\
         0.0000,0.0625,1.5,\n0.0312,0.0938,0.0,25\n",
    ),
    (
        "semicolons",
        "Model;X\nTime;A0;D\n(ms);(mV);\n0,00;0,5;1\n0,25;-1,5;0\n0,50;2,0;1\n",
    ),
    (
        "tabs",
        "#Sample rate: 8000Hz\nTime (s)\tChannel 1 (V)\n-0.5119944736842106\t-0.07884120513254622\n\
         -0.5118694736842105\t0.9852008429664028\n",
    ),
];

/// The SWD fixture with the SWD preset's decode record in it, as `tickwave decode --record`
/// places one: a header that states `auxiliary`, for the targets that read a header.
fn decoded(fixtures: &Path) -> Vec<u8> {
    use escapement_tickwave_decode::record;
    use escapement_tickwave_format::auxiliary::place_decode_record;
    use escapement_tickwave_format::decode::from_memory;
    use escapement_tickwave_view::{Cache, Recording};
    let bytes = fs::read(fixtures.join("identify-swd.tickwave")).unwrap();
    let rec = Recording::open(Arc::new(bytes.clone()), Cache::new(16 << 20)).unwrap();
    let rec = Arc::new(rec);
    let reg = escapement_tickwave_decoders::recipe::registry();
    let channels: Vec<String> = rec.channels().iter().map(|c| c.name.clone()).collect();
    let recipe = reg.presets[0].recipe.on_channels(&reg, &channels, |c| c);
    let w = record::write(&rec, &recipe, &reg).unwrap();
    let f = Footer::parse(&bytes, bytes.len() as u64).unwrap();
    let at = f.trailer.footer_offset as usize;
    let footer = &bytes[at..at + f.trailer.footer_len as usize];
    let placed = place_decode_record(footer, &f, Some(&w.record), from_memory(&bytes)).unwrap();
    let mut out = bytes[..placed.keep as usize].to_vec();
    out.extend(placed.tail);
    out
}

/// The SWD fixture with a sidecar of persistence views bundled: an edge's anchor with a trace of
/// its own anchor, and a kind's.
fn persistence_bundle(fixtures: &Path) -> Vec<u8> {
    use escapement_tickwave_format::bundle::{Tail, bundled_tail};
    use escapement_tickwave_format::decode::from_memory;
    let bytes = fs::read(fixtures.join("identify-swd.tickwave")).unwrap();
    let f = Footer::parse(&bytes, bytes.len() as u64).unwrap();
    let at = f.trailer.footer_offset as usize;
    let record = &bytes[at..at + f.trailer.footer_len as usize];
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{}\"\n\n\
         [[persistence]]\nid = \"eye\"\nanchor = \"SWCLK:rise\"\naround = \"-20ns..80ns\"\n\
         traces = [{{ channel = \"SWDIO\" }}, {{ channel = \"SWDIO\", anchor = \"SWCLK:fall\" }}]\n\n\
         [[persistence]]\nid = \"attach\"\nanchor = \"#attach\"\naround = \"0s..1us\"\n\
         span = \"377ms..378ms\"\ntraces = [{{ channel = \"SWCLK\" }}]\n",
        f.header.content_id
    );
    let files = BTreeMap::from([("identify-swd.annotations.toml".to_owned(), hand)]);
    match bundled_tail(record, &f, files, 3, from_memory(&bytes)).unwrap() {
        Tail::Append { keep, tail } => [&bytes[..keep as usize], &tail[..]].concat(),
        Tail::Recut(_) => panic!("identify-swd's parts don't lie among its data"),
    }
}

/// `len` bytes of a fixed stream from `seed`: a structured target reads any bytes as an input.
fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 32) as u8
        })
        .collect()
}

/// Text on a UART's line, 8N1 at 8.68 ticks a bit, read as `setting` says: a `Case` as its
/// `Arbitrary` reads one. Noise holds no run of bytes to measure a rate from.
fn uart_text(setting: u8) -> Vec<u8> {
    let (mut at, mut high, mut last) = (100.0f64, true, 0);
    // One line, high at first, and each step between its edges after a 1.
    let mut out = vec![1, 1];
    for byte in b"boot ok\r\nadc=1234 temp 23.5\r\n".repeat(2) {
        let data = (0..8).map(|k| byte >> k & 1 == 1);
        for level in [false].into_iter().chain(data).chain([true]) {
            if level != high {
                let edge = at.ceil() as i64;
                out.extend([1, (edge - last - 1) as u8]);
                (high, last) = (level, edge);
            }
            at += 8.68;
        }
    }
    // No more steps, no gaps and no more lines; its end, windows of 100 ticks, from the start.
    out.extend([0, 0, 0]);
    out.extend((at as u16 + 200).to_le_bytes());
    out.extend(100u16.to_le_bytes());
    out.extend([0, 0, setting]);
    out
}

/// An I2C bus at 8 ticks a clock, read as `setting` says: a `Case` as its `Arbitrary` reads one.
/// Noise holds no byte.
fn i2c_bus(setting: u8) -> Vec<u8> {
    // A clock for each bit, START (S) and STOP (P), and one held (_). A register's number written
    // and two bytes read back, an address nobody answers, a 10-bit address written and read, and a
    // byte that a STOP cuts.
    let script = "S101000000000100100S101000010_001101000010101101P\
                  S010110001PS111101000101001010000001110S111101010100000011PS101P";
    let (mut edges, mut levels, mut at) = ([vec![], vec![]], [true; 2], 20u16);
    let mut put = |line: usize, high: bool, at: u16| {
        if std::mem::replace(&mut levels[line], high) != high {
            edges[line].push(at);
        }
    };
    for c in script.chars() {
        if c == '_' {
            at += 60;
            continue;
        }
        put(1, matches!(c, '1' | 'S'), at + 1);
        put(0, true, at + 4);
        if matches!(c, 'S' | 'P') {
            put(1, c == 'P', at + 6);
        }
        put(0, false, at + 8);
        at += 8;
    }
    case(&edges, &[true; 2], at + 100, setting)
}

/// An SPI bus at 4 ticks a clock in mode 0, read as `setting` says: a `Case` as its `Arbitrary` reads
/// one. A flash's ID, two bytes read on four lines after a quad I/O read's command, address and dummy
/// clocks, and a byte that the select's end cuts.
fn spi_bus(setting: u8) -> Vec<u8> {
    // SCK, CS, MOSI, MISO and IO2 to IO7: a digit is a clock's MOSI, MISO, IO2 and IO3, the lowest
    // first, S and P the select's start and end, and _ a pause.
    let script = "S98899999AAA8AAAAPS99989899000120F08888_7419PS989P";
    let mut first = [false; 10];
    (first[1], first[5]) = (true, true);
    let (mut edges, mut levels, mut at) = (vec![vec![]; 10], first, 20u16);
    let mut put = |line: usize, high: bool, at: u16| {
        if std::mem::replace(&mut levels[line], high) != high {
            edges[line].push(at);
        }
    };
    for c in script.chars() {
        match c.to_digit(16) {
            Some(d) => {
                (0..4).for_each(|k| put(2 + k, d >> k & 1 == 1, at));
                put(0, true, at + 2);
                put(0, false, at + 4);
            }
            None if c == '_' => at += 60,
            None => put(1, c == 'P', at + 2),
        }
        at += 4;
    }
    case(&edges, &first, at + 100, setting)
}

/// A `Case` as its `Arbitrary` reads one: each line's level at first and its edges, read in windows of
/// 100 ticks from the start.
fn case(edges: &[Vec<u16>], first: &[bool], end: u16, setting: u8) -> Vec<u8> {
    let mut out = vec![];
    for (line, &high) in edges.iter().zip(first) {
        // Each step between its edges after a 1; no more steps and no gaps.
        out.extend([1, u8::from(high)]);
        let mut last = 0;
        for edge in line {
            out.extend([1, u8::try_from(edge - last - 1).unwrap()]);
            last = *edge;
        }
        out.extend([0, 0]);
    }
    // No more lines; its end, its windows, no local start, not reversed.
    out.push(0);
    out.extend(end.to_le_bytes());
    out.extend(100u16.to_le_bytes());
    out.extend([0, 0, setting]);
    out
}

/// The lengths of the structured targets' seeds.
const NOISE: [usize; 4] = [64, 512, 4096, 16384];

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == ext))
        .collect();
    out.sort();
    out
}

struct Corpus {
    root: PathBuf,
    count: BTreeMap<&'static str, usize>,
}

impl Corpus {
    fn put(&mut self, target: &'static str, name: &str, data: &[u8]) {
        let dir = self.root.join(target);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("seed-{name}")), data).unwrap();
        *self.count.entry(target).or_default() += 1;
    }
}

/// The fixtures this version can't read whole, by design, and what refuses them:
/// `unavailable.tickwave` (`crates/format/examples/unavailable.rs`) has channels whose feature or
/// codec this version doesn't know, stated in its footer's header alone. Its own test
/// (`crates/import/tests/recording.rs`) holds the importer's refusal of it, naming channel V.
const UNREADABLE: &[(&str, &str)] = &[("unavailable", "channel V is unavailable to this reader")];

/// Panics unless `rebuilt`, the file `original`'s structure builds, is refused as `original` is,
/// for `why`, a fixture `UNREADABLE` lists: its footer the same, and the importer's refusal of it
/// the same and naming `why`.
fn refused_as_original(name: &str, original: &[u8], rebuilt: &[u8], why: &str) {
    let footer = |file: &[u8]| Footer::parse_file(file).map(|f| f.header);
    assert_eq!(
        footer(rebuilt).ok(),
        footer(original).ok(),
        "{name}: rebuilt from its structure, another footer"
    );
    let refused = |file: &[u8]| {
        let input: Arc<[u8]> = file.into();
        match recording::read(Arc::new(input)) {
            Ok(_) => panic!("{name}: read whole, which this version shouldn't"),
            Err(e) => e.to_string(),
        }
    };
    let (theirs, ours) = (refused(original), refused(rebuilt));
    assert!(
        theirs.contains(why),
        "{name}: refused for another reason: {theirs}"
    );
    assert_eq!(
        ours, theirs,
        "{name}: rebuilt from its structure, refused otherwise"
    );
}

/// Panics unless `rebuilt`, the file `original`'s structure builds, reads as `original` does: its
/// index, every block and overview block, in order to its end, and matching `original`'s items.
fn reads_as_original(name: &str, original: &[u8], rebuilt: &[u8]) {
    let fail = |what: &str, e: &dyn std::fmt::Display| -> ! {
        panic!("{name}: rebuilt from its structure, {what}: {e}")
    };
    let index = Index::of_file(rebuilt).unwrap_or_else(|e| fail("its index doesn't read", &e));
    for c in 0..index.header().channels.len() {
        if let Err(e) = index.channel_blocks(rebuilt, c) {
            fail("a block doesn't decode", &e);
        }
    }
    for o in 0..index.footer.overview_channels() {
        if let Err(e) = index.footer.strip(o) {
            fail("a strip doesn't decode", &e);
        }
        for li in 0..index.levels[o].len() {
            if let Err(e) = index.level_in(rebuilt, o, li) {
                fail("an overview block doesn't decode", &e);
            }
        }
    }
    let mut reader = Reader::default();
    reader.feed(rebuilt);
    loop {
        match reader.next_event() {
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(e) => fail("it doesn't read in order", &e),
        }
    }
    match reader.end() {
        Ok(Ending::Complete) => {}
        other => fail("it doesn't read to its end", &format!("{other:?}")),
    }
    let input: Arc<[u8]> = original.into();
    let source = recording::read(Arc::new(input)).unwrap().1;
    if let Err(e) = verify(rebuilt, source) {
        fail("it doesn't match the original", &e);
    }
}

fn stem(p: &Path) -> String {
    p.file_stem().unwrap().to_string_lossy().into_owned()
}

/// A recording of what FORMAT.md's revisions added: a phase and runs at phases of their own, a
/// subtraction beside a product, a channel with levels, annotation parts of two generators, and a
/// re-cut with parts that stand alone.
fn revision() -> Vec<u8> {
    use escapement_tickwave_format::header::{
        AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, Exact, IntCoding,
        Levels, Shaping, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_format::model::Ratio;
    use escapement_tickwave_format::recut::Recutter;
    use escapement_tickwave_format::writer::{Bundle, Finish, WriteOptions, Writer};
    let analog = |name: &str| {
        DeclaredChannel::new(
            name.into(),
            DeclaredKind::analog(
                "V".into(),
                Ratio::new(7, 3).unwrap(),
                AnalogCoding::Int(IntCoding::new(12, false).with_scale(Exact::new(1, 1000))),
            )
            .with_phase(Ratio::new(1, 3)),
        )
        .with_source_name(name.to_lowercase())
    };
    let levels = Levels {
        of: "D".into(),
        low: "-0.05".into(),
        high: "-0.05".into(),
    };
    let rx = DeclaredChannel::new("RX".into(), DeclaredKind::digital(false))
        .with_shaping(Shaping::default().with_levels(Some(levels)));
    let timebase = Ratio::integer(1000).unwrap();
    let d = Declaration::new(
        timebase,
        vec![analog("V"), analog("I"), rx],
        vec![SourceHeader::new(
            SourceFormat::Other("seeds".into()),
            timebase,
        )],
    )
    .with_derived(vec![
        Derived::multiply("P", "W", "I", "V"),
        Derived::subtract("D", "V", "V", "I"),
    ])
    .with_overview_shift(4);
    let options = WriteOptions::default()
        .with_level(1)
        .with_block_bytes(64)
        .with_promise_with_items(true);
    let mut w = Writer::new(d, options).unwrap();
    for (run, (tick, phase)) in [(0i64, 1u32), (400, 2), (900, 0)].into_iter().enumerate() {
        for c in 0..2 {
            w.run_at(c, tick, phase, u64::from(run == 2)).unwrap();
        }
        for i in 0..100u64 {
            w.sample(0, i % 4096).unwrap();
            w.sample(1, (3 * i) % 4096).unwrap();
            if i == 25 {
                w.edge(2, tick + 59).unwrap();
            }
            if i % 10 == 0 {
                let t = tick + i as i64 * 7 / 3;
                for (g, id) in [("verge", "m"), ("swd", "p")] {
                    let serde_json::Value::Object(m) =
                        serde_json::json!({"id": format!("{id}/{t}"), "start": t, "end": t + 2})
                    else {
                        unreachable!()
                    };
                    w.annotation(g, m).unwrap();
                }
            }
        }
    }
    let mut file = w.take_output();
    let finish = Finish::default().with_bundle(Some(Bundle::generated("rev".into())));
    file.extend(w.finish(1200, &[1200], finish).unwrap().tail);
    // Again through a re-cut, which takes a channel's items a block at a time: its annotations
    // as parts that stand alone.
    let mut r = Recutter::new(WriteOptions::default().with_level(1));
    r.feed(&file).unwrap();
    let mut out = r.take_output();
    out.extend(r.finish().unwrap().tail);
    out
}

/// A structured input holding `bytes` as they are, with no preamble of its own.
fn raw(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![fz::NO_PREAMBLE, 0, RAW];
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

/// A sigrok session file's members, as the sigrok target's structured input holds them.
fn members(sr: &[u8]) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(sr)).unwrap();
    let mut out = vec![1, zip.len() as u8];
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let deflated = f.compression() == zip::CompressionMethod::Deflated;
        let mut content = Vec::new();
        std::io::Read::read_to_end(&mut f, &mut content).unwrap();
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out.push(u8::from(deflated));
        out.extend_from_slice(&(content.len() as u32).to_le_bytes());
        out.extend_from_slice(&content);
    }
    out
}

/// A session whose unitsize is 1,000,000,000, its logic member one byte whose headers state
/// 1,000,000,000: a size stated at no cost, which the reader once sized its scan by.
fn stated_unitsize() -> Vec<u8> {
    let meta = "[global]\nsigrok version=0.5.2\n\n[device 1]\ncapturefile=logic-1\n\
                total probes=3\nsamplerate=1 MHz\nprobe1=A\nprobe3=C\nunitsize=1000000000\n";
    let mut out = vec![1, 3];
    for (name, flags, content) in [
        ("version", 0u8, &b"2"[..]),
        ("metadata", 0, meta.as_bytes()),
        ("logic-1-1", 2, &[1][..]),
    ] {
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out.push(flags);
        out.extend_from_slice(&(content.len() as u32).to_le_bytes());
        out.extend_from_slice(content);
        if flags & 2 != 0 {
            out.extend_from_slice(&1_000_000_000u32.to_le_bytes());
        }
    }
    out
}

/// A version 1 file as a version 0 export writes it, as import/tests/saleae.rs's `v1_to_v0`: no
/// chunk count, and no rate in a digital file or trigger in an analog one.
fn v1_to_v0(v1: &[u8]) -> Vec<u8> {
    let kind = i32::from_le_bytes(v1[12..16].try_into().unwrap());
    let mut v0 = v1[..8].to_vec();
    v0.extend(0i32.to_le_bytes());
    v0.extend(kind.to_le_bytes());
    if kind == 0 {
        v0.extend(&v1[24..28]);
        v0.extend(&v1[36..]);
    } else {
        v0.extend(&v1[24..32]);
        let rate = f64::from_le_bytes(v1[40..48].try_into().unwrap());
        v0.extend((rate as u64).to_le_bytes());
        v0.extend(&v1[48..]);
    }
    v0
}

/// A Saleae export's files, as the saleae target's input holds them, after its rate byte; in
/// version 0 where `v0`.
fn export(dir: &Path, v0: bool) -> Vec<u8> {
    let files = files(dir, "bin")
        .into_iter()
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name, fs::read(&p).unwrap())
        })
        .collect();
    pack(files, v0)
}

/// Named version 1 files as the saleae target's input holds them, after its rate byte; in version
/// 0 where `v0`.
fn pack(files: Vec<(String, Vec<u8>)>, v0: bool) -> Vec<u8> {
    let mut out = vec![files.len() as u8];
    for (name, bytes) in files {
        let bytes = if v0 { v1_to_v0(&bytes) } else { bytes };
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&bytes);
    }
    out
}

/// A Logic MSO export whose files record two rates: two analog files at 25 MS/s, beginning at
/// `analog_begin`, beside a digital file timestamped at 1 GHz from −7 ms, as
/// import/tests/saleae.rs's `mso_from` writes it. In version 0, the digital edges' 1 GHz grid is
/// faster than the analog rate, so it is inferred.
fn mixed_rates(v0: bool, analog_begin: f64) -> Vec<u8> {
    let begin = -0.007f64;
    let header = |kind: i32| {
        let mut b = b"<SALEAE>".to_vec();
        b.extend(1i32.to_le_bytes());
        b.extend(kind.to_le_bytes());
        b.extend(1i64.to_le_bytes());
        b
    };
    let edges = [100u32, 517, 4_000, 4_001, 19_999];
    let mut digital = header(0);
    digital.extend(0u32.to_le_bytes());
    digital.extend(1e9f64.to_le_bytes());
    digital.extend(begin.to_le_bytes());
    digital.extend((begin + 20e-6).to_le_bytes());
    digital.extend((edges.len() as i64).to_le_bytes());
    for k in edges {
        digital.extend((begin + f64::from(k) * 1e-9).to_le_bytes());
    }
    let analog = |channel: u8| {
        let mut b = header(1);
        // Its begin, trigger, rate, downsample and count.
        b.extend(analog_begin.to_le_bytes());
        b.extend(0f64.to_le_bytes());
        b.extend(25e6f64.to_le_bytes());
        b.extend(1u64.to_le_bytes());
        b.extend(64u64.to_le_bytes());
        for i in 0..64u8 {
            b.extend((f32::from(i) * 0.25 - f32::from(channel)).to_le_bytes());
        }
        b
    };
    let files = vec![
        ("analog_0.bin".to_owned(), analog(0)),
        ("analog_1.bin".to_owned(), analog(1)),
        ("digital_3_0.bin".to_owned(), digital),
    ];
    pack(files, v0)
}

#[derive(Parser)]
struct Args {
    /// The repository, whose fixtures, testdata and local corpora the seeds are made from.
    repo: PathBuf,
    /// Where each target's seeds go, in a directory of its own.
    root: PathBuf,
}

fn main() {
    let Args { repo, root } = Args::parse();
    let mut c = Corpus {
        root,
        count: BTreeMap::new(),
    };
    // The record target's first, from a recording it writes itself: its record's payload and
    // each of its checkpoints.
    for (k, input) in fz::decode_record::seeds().iter().enumerate() {
        c.put("record", &format!("fixture-{k}"), input);
    }
    // The programs of `contract` read their lengths first, so noise makes ones that play to the end.
    for k in 0..48 {
        c.put("contract", &format!("noise-{k}"), &noise(k + 1, 4096));
    }
    // Those that send something, from streams short enough that a part of them is no more of it.
    for target in ["decode_can", "decode_swd_sent", "decode_windows"] {
        for k in 0..64 {
            let len = [100, 200, 400][k as usize % 3];
            c.put(target, &format!("noise-{k}"), &noise(k + 1, len));
        }
    }
    // The structured targets', from no fixture: a few lengths of a fixed stream each.
    let noise: Vec<(String, Vec<u8>)> = (NOISE.iter().enumerate())
        .map(|(k, &len)| (format!("noise-{len}"), noise(k as u64 + 1, len)))
        .collect();
    for target in [
        "writer",
        "csv_table",
        "decode_swd",
        "decode_jtag",
        "decode_cjtag",
        "decode_uart",
        "decode_i2c",
        "decode_spi",
    ] {
        for (name, bytes) in &noise {
            c.put(target, name, bytes);
        }
    }
    // 8N1 measured, and at the rate it was sent at.
    let text = [("text-measured", 3), ("text", 153)].map(|(n, s)| (n.to_owned(), uart_text(s)));
    for (name, bytes) in &text {
        c.put("decode_uart", name, bytes);
    }
    // Every edge counting, and with pulses under 3 ticks passed over.
    let bus = [("bus", 0x30), ("bus-filtered", 0x33)].map(|(n, s)| (n.to_owned(), i2c_bus(s)));
    for (name, bytes) in &bus {
        c.put("decode_i2c", name, bytes);
    }
    // On four lines with the mode measured, by the flash's commands, and with no select in mode 0.
    let flash = [("flash", 30), ("flash-commands", 35), ("no-select", 16)];
    let flash = flash.map(|(n, s)| (n.to_owned(), spi_bus(s)));
    for (name, bytes) in &flash {
        c.put("decode_spi", name, bytes);
    }
    // The restore target's, from no fixture: states the decoders wrote on their targets' seeds,
    // and on a sample of their local corpora, where those are there.
    let stacks = [
        "decode_swd",
        "decode_jtag",
        "decode_cjtag",
        "decode_uart",
        "decode_i2c",
        "decode_spi",
    ];
    for (stack, target) in stacks.iter().enumerate() {
        let mut cases = noise.clone();
        match *target {
            "decode_uart" => cases.extend(text.clone()),
            "decode_i2c" => cases.extend(bus.clone()),
            "decode_spi" => cases.extend(flash.clone()),
            _ => {}
        }
        if let Ok(d) = fs::read_dir(repo.join("fuzz/corpus").join(target)) {
            let mut local: Vec<PathBuf> = d.flatten().map(|e| e.path()).collect();
            local.sort();
            let every = (local.len() / 64).max(1);
            for p in local.iter().step_by(every) {
                cases.push((stem(p), fs::read(p).unwrap()));
            }
        }
        for (name, case) in &cases {
            for (k, input) in fz::restore::seeds(stack, case).iter().enumerate() {
                c.put("restore", &format!("{target}-{name}-{k}"), input);
            }
        }
    }
    let fixtures = repo.join("web/fixtures");
    let mut recordings: Vec<(String, Vec<u8>, bool)> =
        vec![("decoded".into(), decoded(&fixtures), false)];
    recordings.extend(
        files(&fixtures, "tickwave")
            .iter()
            .map(|p| (stem(p), fs::read(p).unwrap(), false)),
    );
    recordings.extend(
        files(&fixtures.join("crafted"), "tickwave")
            .iter()
            .map(|p| (stem(p), fs::read(p).unwrap(), true)),
    );
    recordings.push(("revision".into(), revision(), false));
    recordings.push(("persistence".into(), persistence_bundle(&fixtures), false));

    for (name, bytes, crafted) in &recordings {
        let (name, bytes, crafted) = (name.as_str(), &bytes[..], *crafted);
        let s = fz::structure(bytes).expect("a fixture structures");
        let rebuilt = fz::file(&s);
        match UNREADABLE.iter().find(|(n, _)| *n == name) {
            Some(&(_, why)) => refused_as_original(name, bytes, &rebuilt, why),
            None if !crafted => reads_as_original(name, bytes, &rebuilt),
            None => {}
        }
        let mut cut = Vec::new();
        // Cut before its footer, and at a few bytes inside a record.
        if let Ok(f) = Footer::parse_file(bytes) {
            let at = f.trailer.footer_offset as usize;
            cut.push(("unfinished", fz::structure(&bytes[..at]).unwrap()));
            cut.push((
                "cut-mid",
                fz::structure(&bytes[..at.saturating_sub(37).max(12)]).unwrap(),
            ));
        }
        for target in [
            "footer", "block", "reader", "recut", "repair", "verify", "view", "against",
        ] {
            let prefixed = |data: &[u8]| -> Vec<u8> {
                match target {
                    "view" => [&[0u8; fz::VIEW_ASKS][..], data].concat(),
                    "against" => [&[0u8][..], data].concat(),
                    _ => data.to_vec(),
                }
            };
            c.put(target, name, &prefixed(&s));
            // Behind each branch the first byte picks: 0 and 4 rebuild a merge's header, 1 and 3 a
            // shaped conversion's, 2 merges it as it is and 5 anchored. A merge copies what it
            // can of a recording that reads, so its blocks reach the writer whole. Over 6, a bit
            // each: the merge cuts (1), moves (2) or stretches (4) the recording, each a channel
            // it encodes in place of copying, or aligns the fixture by 7 merged ticks (8).
            if target == "against" {
                for (what, mode) in [
                    ("shape", 1u8),
                    ("merge", 2),
                    ("anchored", 5),
                    ("merge-cut", 2 + 6),
                    ("merge-moved", 2 + 6 * 2),
                    ("merge-stretched", 2 + 6 * 4),
                    ("merge-aligned", 2 + 6 * 8),
                    ("merge-shaped", 2 + 6 * 15),
                ] {
                    c.put(
                        target,
                        &format!("{name}-{what}"),
                        &[&[mode][..], &s].concat(),
                    );
                }
            }
            // What this version doesn't know, and every compressed body at its kind's limit.
            if matches!(target, "footer" | "block" | "reader" | "view") {
                for (what, flags) in [
                    ("unknown", fz::REQUIRES | fz::CODEC | fz::OPERATION),
                    ("limits", fz::LIMITS),
                ] {
                    let mut moded = s.clone();
                    moded[0] |= flags;
                    c.put(target, &format!("{name}-{what}"), &prefixed(&moded));
                }
            }
            if matches!(target, "footer" | "reader" | "repair" | "recut") {
                c.put(target, &format!("{name}-raw"), &prefixed(&raw(bytes)));
            }
            if matches!(target, "reader" | "recut" | "repair") {
                for (what, data) in &cut {
                    c.put(target, &format!("{name}-{what}"), &prefixed(data));
                }
            }
        }
    }

    // A merge of two fixtures and a moved and cut conversion, for the target that checks a
    // header against what it says it came from.
    let read = |name: &str| -> merge::Input {
        let bytes: Arc<[u8]> = fs::read(fixtures.join(name)).unwrap().into();
        merge::Input::read(Arc::new(bytes), name.trim_end_matches(".tickwave")).unwrap()
    };
    let mut out = std::io::Cursor::new(Vec::new());
    merge::merge(
        &|| Ok(vec![read("identify-swd.tickwave"), read("energy.tickwave")]),
        &merge::Settings {
            level: 1,
            ..merge::Settings::default()
        },
        &Quiet,
        &mut out,
    )
    .expect("the fixtures merge");
    c.put(
        "against",
        "merged",
        &[&[0u8][..], &fz::structure(out.get_ref()).unwrap()].concat(),
    );
    // A merge whose first channel's source is stretched, so its ticks aren't whole ones of the
    // merge's: merged again and moved a tick, behind 2 + 6 * 2, its blocks can't be copied.
    let mut out = std::io::Cursor::new(Vec::new());
    merge::merge(
        &|| Ok(vec![read("identify-swd.tickwave"), read("energy.tickwave")]),
        &merge::Settings {
            inputs: vec![merge::InputSettings {
                stretch: Some("+20ppm".into()),
                ..merge::InputSettings::default()
            }],
            level: 1,
            ..merge::Settings::default()
        },
        &Quiet,
        &mut out,
    )
    .expect("the fixtures merge, one stretched");
    c.put(
        "against",
        "merged-stretched-moved",
        &[&[2 + 6 * 2][..], &fz::structure(out.get_ref()).unwrap()].concat(),
    );
    let vcd_path = repo.join("testdata/import/demo-logic.vcd");
    let vcd_bytes = fs::read(&vcd_path).unwrap();
    let channels = vcd::read_from(&vcd_bytes[..], "demo-logic.vcd")
        .unwrap()
        .recording
        .channels
        .iter()
        .map(|c| c.name.clone())
        .collect::<Vec<_>>();
    let mut out = std::io::Cursor::new(Vec::new());
    convert::convert(
        &|| Ok(vcd::read_from(&vcd_bytes[..], "demo-logic.vcd")?.recording),
        &Settings {
            level: 1,
            block_kib: 1,
            offsets: vec![(channels[1].clone(), "3".into())],
            keeps: vec![(channels[0].clone(), Some("10".into()), Some("200".into()))],
            ..Settings::default()
        },
        &Quiet,
        &mut out,
    )
    .expect("the VCD converts, moved and cut");
    c.put(
        "against",
        "shaped",
        &[&[1u8][..], &fz::structure(out.get_ref()).unwrap()].concat(),
    );

    // Sidecars: the hand-written file, then each included file's name and text, apart by NULs.
    let toml = fs::read(fixtures.join("identify-swd.annotations.toml")).unwrap();
    let jsonl = fs::read(fixtures.join("identify-swd.swd.jsonl")).unwrap();
    let sidecar = [&toml[..], b"\0identify-swd.swd.jsonl\0", &jsonl[..]].concat();
    c.put("annotations", "identify-swd", &sidecar);
    c.put("annotations", "hand-only", &toml);
    // With roles in both files, a stored view, and a role that breaks a bound.
    let roles = [
        &toml[..],
        b"\n[view]\nchannels = [\"SWDIO\"]\nstart = \"377 ms\"\nend = \"378 ms\"\ncolour = [\"#d9480f\", \"#ff8a50\"]\n\n[[role]]\nname = \"neither\"\nlabel = \"neither drives\"\ncolour = [\"#8a8a8a\", \"#5c5c5c\"]\ndash = [2, 1]\n\n[[role]]\nname = \"probe\"\ndash = [1]\n",
    ]
    .concat();
    // The generator's first line, its roles set whatever it declares already.
    let head_end = jsonl.iter().position(|&b| b == b'\n').unwrap();
    let mut head: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(&jsonl[..head_end]).unwrap();
    head.insert(
        "role".into(),
        serde_json::json!([{"name": "probe", "label": "probe drives"}, {"name": "target", "label": "target drives", "weight": 1}]),
    );
    let declaring = [&serde_json::to_vec(&head).unwrap()[..], &jsonl[head_end..]].concat();
    c.put(
        "annotations",
        "roles",
        &[&roles[..], b"\0identify-swd.swd.jsonl\0", &declaring[..]].concat(),
    );
    // A 1.1 file: `[[decode]]` tables, one reading another, and aliases of decoded items, one with
    // a discriminator. Then each rule broken: a table named as the generator, a cycle, a channel
    // the recording lacks, and a citation of no item's shape.
    let format = |text: &[u8]| {
        String::from_utf8_lossy(text).replacen(
            "format = \"tickwave-annotations/1\"",
            "format = \"tickwave-annotations/1.1\"",
            1,
        )
    };
    let decoding = format(&toml)
        + "\n[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\nlabel = \"SWD\"\n\
           inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n\n[[decode]]\nid = \"adi\"\n\
           decoder = \"adiv5\"\nversion = 1\ninputs = { transfers = { analysis = \"wire\" } }\n\
           settings = { pause = \"20 ms\", list = [1, 2] }\n\n[[annotation]]\nid = \"read\"\n\
           ref = \"wire/transfer/377094557\"\nlabel = \"The first read\"\n\
           values = { asked = \"1 MHz\" }\n\n[[annotation]]\nid = \"access\"\n\
           ref = \"adi/access/377094557.1\"\n";
    c.put(
        "annotations",
        "decode",
        &[
            decoding.as_bytes(),
            b"\0identify-swd.swd.jsonl\0",
            &jsonl[..],
        ]
        .concat(),
    );
    let broken = format(&toml)
        + "\n[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\ninputs = {}\n\n\
           [[decode]]\nid = \"a\"\ndecoder = \"d\"\nversion = 1\n\
           inputs = { up = { analysis = \"b\" }, clock = \"TCK\" }\n\n[[decode]]\nid = \"b\"\n\
           decoder = \"d\"\nversion = 4294967296\ninputs = { up = { analysis = \"a\" } }\n\n\
           [[annotation]]\nid = \"bad\"\nref = \"a/kind/0123\"\nchannels = [\"SWCLK\"]\n";
    c.put(
        "annotations",
        "decode-broken",
        &[broken.as_bytes(), b"\0identify-swd.swd.jsonl\0", &jsonl[..]].concat(),
    );
    // A 1.2 file's overlays, read against unavailable's header too (V, I, J and S in volts, P in
    // watts, Q in V², D digital): one of each scale, with a trace's series, colour and dash, and
    // traces as a list and as tables. Then each rule broken: a fifth trace without a dash, a
    // channel named in an overlay before, no scale, a digital channel, a shared scale over two
    // units; and a 1.1 file that holds one.
    let overlaid = |minor: &str, tables: &str| {
        String::from_utf8_lossy(&toml).replacen(
            "format = \"tickwave-annotations/1\"",
            &format!("format = \"tickwave-annotations/1{minor}\""),
            1,
        ) + tables
    };
    let overlays = overlaid(
        ".2",
        "\n[[overlay]]\nlabel = \"Rails\"\nscale = \"shared\"\ntraces = [{ channel = \"I\", \
         series = \"verge\", colour = [\"#d9480f\", \"#ff8a50\"] }, { channel = \"J\" }, \
         { channel = \"S\", dash = [2, 1] }]\n\n[[overlay]]\nscale = \"own\"\n\n\
         [[overlay.traces]]\nchannel = \"V\"\n\n[[overlay.traces]]\nchannel = \"P\"\n",
    );
    c.put("annotations", "overlays", overlays.as_bytes());
    let broken = overlaid(
        ".2",
        "\n[[overlay]]\nscale = \"own\"\ntraces = [{ channel = \"I\" }, { channel = \"J\" }, \
         { channel = \"S\" }, { channel = \"P\" }, { channel = \"Q\" }]\n\n[[overlay]]\n\
         scale = \"own\"\ntraces = [{ channel = \"V\" }, { channel = \"Q\" }]\n\n[[overlay]]\n\
         label = \"again\"\nscale = \"own\"\ntraces = [{ channel = \"V\" }, { channel = \"I\" }]\n\n\
         [[overlay]]\ntraces = [{ channel = \"I\" }, { channel = \"J\" }]\n\n[[overlay]]\n\
         scale = \"own\"\ntraces = [{ channel = \"I\" }, { channel = \"D\" }]\n\n[[overlay]]\n\
         scale = \"shared\"\ntraces = [{ channel = \"I\" }, { channel = \"P\" }]\n",
    );
    c.put("annotations", "overlays-broken", broken.as_bytes());
    c.put(
        "annotations",
        "overlays-1.1",
        overlaid(
            ".1",
            "\n[[overlay]]\nscale = \"own\"\ntraces = [{ channel = \"I\" }, { channel = \"P\" }]\n",
        )
        .as_bytes(),
    );
    // A 1.3 file's persistence views, read against unavailable's header: an edge anchor on D with
    // a span, a paint filter, a shared scale and a trace of its own anchor; a kind's anchor over
    // an annotation's span, its traces as tables; and a decoded item's anchor. Then each rule
    // broken: an analog channel's edge, a window after the occurrence, a span past the capture,
    // a role nobody declares, no scale, a channel twice under one anchor, a fifth analog trace
    // without a dash, an id given twice and a key unknown; and a 1.2 file that holds one. Then
    // the same views as JSON, read against identify-swd's header.
    let persistence = overlaid(
        ".3",
        "\n[[role]]\nname = \"probe\"\n\n[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
         inputs = { SWCLK = \"D\", SWDIO = \"D\" }\n\n[[persistence]]\nid = \"eye\"\n\
         label = \"Eye\"\nanchor = \"D:rise\"\naround = \"-20ns..80ns\"\nspan = \"0s..50us\"\n\
         paint = { channel = \"D\", role = \"probe\" }\nscale = \"shared\"\n\
         traces = [{ channel = \"I\", series = \"verge\", colour = [\"#d9480f\", \"#ff8a50\"] }, \
         { channel = \"J\", dash = [2, 1] }, { channel = \"D\", anchor = \"D:fall\" }]\n\n\
         [[persistence]]\nid = \"attach\"\nanchor = \"#attach\"\naround = \"0s..1us\"\n\
         span = \"@attach\"\n\n[[persistence.traces]]\nchannel = \"D\"\n\n\
         [[persistence.traces]]\nchannel = \"V\"\n\n[[persistence]]\nid = \"transfers\"\n\
         anchor = \"wire/transfer\"\naround = \"-1us..1us\"\nscale = \"own\"\n\
         traces = [{ channel = \"V\" }, { channel = \"P\" }]\n",
    );
    c.put("annotations", "persistence", persistence.as_bytes());
    let broken = overlaid(
        ".3",
        "\n[[persistence]]\nid = \"a\"\nanchor = \"V:rise\"\naround = \"-20ns..80ns\"\n\
         traces = [{ channel = \"D\" }]\n\n[[persistence]]\nid = \"b\"\nanchor = \"D:edge\"\n\
         around = \"10ns..80ns\"\nspan = \"0s..1s\"\npaint = { channel = \"D\", role = \"host\" }\n\
         traces = [{ channel = \"D\" }]\n\n[[persistence]]\nid = \"c\"\nanchor = \"D:fall\"\n\
         around = \"-1us..1us\"\ntraces = [{ channel = \"I\" }, { channel = \"J\" }, \
         { channel = \"D\" }, { channel = \"D\" }]\n\n[[persistence]]\nid = \"d\"\n\
         anchor = \"#attach\"\naround = \"0s..1us\"\nscale = \"own\"\ntraces = [{ channel = \"I\" }, \
         { channel = \"J\" }, { channel = \"S\" }, { channel = \"V\" }, { channel = \"P\" }]\n\n\
         [[persistence]]\nid = \"d\"\nanchor = \"nope/kind\"\naround = \"0s..1us\"\nstride = 2\n\
         traces = [{ channel = \"D\", width = 2 }]\n",
    );
    c.put("annotations", "persistence-broken", broken.as_bytes());
    c.put(
        "annotations",
        "persistence-1.2",
        overlaid(
            ".2",
            "\n[[persistence]]\nid = \"eye\"\nanchor = \"D:rise\"\naround = \"-20ns..80ns\"\n\
             traces = [{ channel = \"D\" }]\n",
        )
        .as_bytes(),
    );
    let json = serde_json::json!({
        "format": "tickwave-annotations/1.3",
        "recording_id": "blake3:00",
        "decode": [{"id": "wire", "decoder": "swd", "version": 1,
                    "inputs": {"SWCLK": "SWCLK", "SWDIO": "SWDIO"}}],
        "persistence": [
            {"id": "eye", "anchor": "SWCLK:rise", "around": "-20ns..80ns",
             "traces": [{"channel": "SWDIO"}, {"channel": "SWCLK", "anchor": "SWCLK:fall"}]},
            {"id": "reads", "anchor": "wire/transfer", "around": "-1us..4us",
             "span": "377ms..378ms", "paint": {"channel": "SWDIO", "role": "target"},
             "traces": [{"channel": "SWDIO", "dash": [2, 1]}]},
        ],
    });
    c.put(
        "annotations",
        "persistence-json",
        &serde_json::to_vec(&json).unwrap(),
    );
    for (name, op) in [
        (
            "insert",
            r#"{"op":"insert","index":1,"fields":{"id":"x","start":"1 ms","end":5,"channels":["SWCLK"],"measure":{"channel":"SWCLK","what":"rate"}}}"#,
        ),
        (
            "replace",
            r#"{"op":"replace","index":0,"fields":{"id":"y","ref":"swd/wait/379065159","label":"z"}}"#,
        ),
        ("remove", r#"{"op":"remove","index":2}"#),
        ("move", r#"{"op":"move","from":0,"to":3}"#),
        (
            "decode",
            r#"{"op":"decode","recipe":"[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\ninputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\nsettings = { turnaround = 2 }\n"}"#,
        ),
        ("decode-none", r#"{"op":"decode","recipe":""}"#),
        (
            "view",
            r#"{"op":"view","channels":["SWDIO"],"start":"1 ms","end":5}"#,
        ),
        ("view-none", r#"{"op":"view","channels":[]}"#),
        (
            "overlay",
            r#"{"op":"overlay","fields":{"scale":"own","traces":[{"channel":"V"},{"channel":"I","dash":[2,1]}]}}"#,
        ),
        (
            "role",
            r##"{"op":"role","fields":{"name":"probe","label":null,"colour":["#2060c0","#70a0ff"]}}"##,
        ),
    ] {
        c.put("edit", name, &[&toml[..], b"\0", op.as_bytes()].concat());
    }
    c.put(
        "edit",
        "start",
        br#"\0{"op":"start","recording":"r.tickwave","recording_id":"blake3:00"}"#,
    );
    // A file with tables, one kept, one changed and one added.
    let recipe = r#"{"op":"decode","recipe":"[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\nlabel = \"SWD\"\ninputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n\n[[decode]]\nid = \"adi\"\ndecoder = \"adiv5\"\nversion = 1\ninputs = { transfers = { analysis = \"wire\" } }\nsettings = { pause = \"1 ms\", list = [1, 2] }\n\n[[decode]]\nid = \"clock\"\ndecoder = \"clock\"\nversion = 1\ninputs = { clock = \"SWCLK\" }\n"}"#;
    c.put(
        "edit",
        "decode-tables",
        &[decoding.as_bytes(), b"\0", recipe.as_bytes()].concat(),
    );
    c.put(
        "edit",
        "decode-overlays",
        &[overlays.as_bytes(), b"\0", recipe.as_bytes()].concat(),
    );
    let label = br#"{"op":"overlay","of":["V","P"],"fields":{"label":"Port"}}"#;
    let label = [overlays.as_bytes(), b"\0", label].concat();
    c.put("edit", "overlay-table", &label);

    for p in files(&fixtures.join("zip"), "zip") {
        let name = p.file_stem().unwrap().to_string_lossy().into_owned();
        c.put("zip", &name, &fs::read(&p).unwrap());
    }
    let import = repo.join("testdata/import");
    for p in files(&import, "sr") {
        let name = p.file_stem().unwrap().to_string_lossy().into_owned();
        let bytes = fs::read(&p).unwrap();
        c.put("zip", &name, &bytes);
        c.put(
            "sigrok",
            &format!("{name}-raw"),
            &[&[0u8][..], &bytes].concat(),
        );
        c.put("sigrok", &name, &members(&bytes));
        c.put(
            "convert",
            &name,
            &[&[1u8, 0][..], &members(&bytes)].concat(),
        );
    }
    c.put("sigrok", "stated-unitsize", &stated_unitsize());
    for p in files(&import, "vcd") {
        let name = p.file_stem().unwrap().to_string_lossy().into_owned();
        let bytes = fs::read(&p).unwrap();
        c.put("vcd", &name, &bytes);
        c.put(
            "convert",
            &format!("{name}-vcd"),
            &[&[2u8, 0][..], &bytes].concat(),
        );
    }
    for (name, text) in SHEETS {
        c.put("csv", name, text.as_bytes());
        c.put(
            "convert",
            &format!("{name}-csv"),
            &[&[3u8, 0][..], text.as_bytes()].concat(),
        );
    }
    for dir in ["identify-swd", "swd50-cut", "two-starts"] {
        for v0 in [false, true] {
            let e = export(&repo.join("testdata/saleae").join(dir), v0);
            let name = if v0 {
                format!("{dir}-v0")
            } else {
                dir.to_owned()
            };
            // Rate byte 0 takes what the files record, or infers it.
            c.put("saleae", &name, &[&[0u8][..], &e].concat());
            c.put("convert", &name, &[&[0u8, 0, 0][..], &e].concat());
        }
    }
    // The analog files 16 ns after the digital file, and 10.0005 ns before it.
    for (name, analog_begin) in [
        ("mixed-rates", -0.006999984),
        ("analog-first", -0.0070000100005),
    ] {
        for v0 in [false, true] {
            let e = mixed_rates(v0, analog_begin);
            let name = if v0 {
                format!("{name}-v0")
            } else {
                name.to_owned()
            };
            c.put("saleae", &name, &[&[0u8][..], &e].concat());
            c.put("convert", &name, &[&[0u8, 0, 0][..], &e].concat());
        }
    }
    for (target, n) in &c.count {
        println!("{target}: {n} seeds");
    }
}
