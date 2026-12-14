//! The decode record (FORMAT.md, "Decode record"), as instructions and estimated cycles under
//! Callgrind, on a recording of synthetic SWD written in memory: 2,000 transfers of MEM-AP reads
//! through DRW at 4 MHz, with SWD, ADIv5, MEM-AP and SWD's sessions over them, each wire decoder
//! reading windows of 100 µs as a record's pass does.
//!
//! - `record_write`: the pass that writes the record, a checkpoint due every 2^14 units of work:
//!   the forward pass, the density overview it counts, each checkpoint taken as data, and the
//!   frames compressed.
//! - `record_open`: the record opened from its bytes, its head and density overview decoded and
//!   held to their rules, and its first checkpoint frame decoded.
//! - `record_overview`: the same record with a density overview as big as a long capture's
//!   in its shape, 720,000 buckets over its four analyses' rows, opened, and each analysis's
//!   overview built from it as a view binds: the ladders, or their finest levels alone as an
//!   inset's.
//! - `record_restore`: on a host whose forward pass hasn't run, the checkpoint a reader takes for
//!   a window in the recording's middle: its frame decoded, the checkpoint held to the host's
//!   rules and restored as a window chain.
//! - `record_derive`: that, and the window chain run until the window settles.
//! - `record_change`: on cJTAG's wires over 2,000 DR scans, with cJTAG and JTAG on them and the
//!   record of both in the file, as a view binds them, a 6 µs window in the middle drawn from the
//!   record; then cJTAG's TDO threshold changed, a setting that changes only who it says drives,
//!   and everything until the window draws exact again.
use std::collections::BTreeMap;
use std::hint::black_box;
use std::sync::Arc;

use escapement_tickwave_bench::{CJTAG_WIRES_HZ, cjtag_wires, digital_declaration, digital_file};
use escapement_tickwave_decode::recipe::{self, Recipe, Registry};
use escapement_tickwave_decode::record::{self, At, Options, Reading, Written};
use escapement_tickwave_decode::{Derived, Host, HostOptions, KindDecl, Schema, Span, Tick};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_egui::track::Density;
use escapement_tickwave_format::auxiliary;
use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_format::decode_record as rec;
use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_present::decoding::{Asked, Change, DecodeOptions, Running, Taking};
use escapement_tickwave_view::{Cache, Recording};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

/// A bit every 250 ns: SWD at 4 MHz, at 1 GHz.
const PERIOD: Tick = 250;
const TRANSFERS: u32 = 2_000;
const SPACING: u64 = 1 << 14;
/// The window derived: 100 µs.
const WINDOW: Tick = 100_000;

const RECIPE: &str = r#"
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
"#;

/// SWD bits: SELECT, CSW and TAR written, then DRW reads, each with its data from RDBUFF.
fn bits() -> Vec<bool> {
    let mut out = vec![false; 8];
    let mut put = |ap: bool, read: bool, addr: u8, data: u32| {
        let (a2, a3) = (addr & 4 != 0, addr & 8 != 0);
        out.extend([
            true,
            ap,
            read,
            a2,
            a3,
            ap ^ read ^ a2 ^ a3,
            false,
            true,
            true,
        ]);
        out.extend([true, false, false]);
        if !read {
            out.push(true);
        }
        out.extend((0..32).map(|k| data >> k & 1 != 0));
        out.push(data.count_ones() % 2 == 1);
        if read {
            out.push(true);
        }
        out.extend([false, false]);
    };
    put(false, false, 0x8, 0);
    put(true, false, 0x0, 0x2300_0012);
    put(true, false, 0x4, 0x2000_0000);
    for k in 0..TRANSFERS / 2 {
        put(true, true, 0xC, 0);
        put(false, true, 0xC, k.wrapping_mul(2_654_435_761));
    }
    out.extend([false; 8]);
    out
}

/// The bits on SWCLK and SWDIO, written as a recording in memory.
fn recording() -> Arc<Recording> {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let digital = |n: &str| {
        DeclaredChannel::new(n.into(), DeclaredKind::digital(false))
            .with_source_name(n.to_lowercase())
    };
    let d = Declaration::new(
        timebase,
        vec![digital("SWCLK"), digital("SWDIO")],
        vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
    )
    .with_overview_shift(6);
    let mut wr = Writer::new(d, WriteOptions::default()).unwrap();
    let mut file = wr.take_output();
    let mut level = false;
    let bits = bits();
    for (k, &b) in bits.iter().enumerate() {
        let at = 10 + k as Tick * PERIOD;
        if b != level {
            wr.edge(1, at).unwrap();
            level = b;
        }
        wr.edge(0, at + PERIOD / 2).unwrap();
        wr.edge(0, at + PERIOD).unwrap();
    }
    let end = 10 + (bits.len() as Tick + 1) * PERIOD;
    file.extend(wr.take_output());
    file.extend(&wr.finish(end, &[end; 2], Finish::default()).unwrap().tail);
    Arc::new(Recording::open(Arc::new(file), Cache::new(8 << 20)).unwrap())
}

fn options() -> Options {
    let mut o = Options::default();
    o.spacing = SPACING;
    o
}

fn expect(r: &Recording) -> rec::Expect {
    rec::Expect::new(*r.content_id().unwrap().as_bytes(), r.length())
}

fn written(r: &Arc<Recording>, recipe: &Recipe, reg: &Registry) -> Written {
    record::write_with(r, recipe, reg, options()).unwrap()
}

fn to_write(_: ()) -> (Arc<Recording>, Recipe, Registry) {
    (recording(), Recipe::parse(RECIPE).unwrap(), registry())
}

#[library_benchmark]
#[bench::swd(args = ((),), setup = to_write)]
fn record_write((r, recipe, reg): (Arc<Recording>, Recipe, Registry)) -> Written {
    black_box(written(&r, &recipe, &reg))
}

fn to_open(_: ()) -> (Vec<u8>, rec::Expect) {
    let (r, recipe, reg) = to_write(());
    (written(&r, &recipe, &reg).record, expect(&r))
}

#[library_benchmark]
#[bench::swd(args = ((),), setup = to_open)]
fn record_open((bytes, e): (Vec<u8>, rec::Expect)) -> usize {
    let opened = rec::Opened::open_whole(&bytes, &e).unwrap();
    let (offset, len) = opened.frame_at(0).unwrap();
    let frame = &bytes[offset as usize..(offset + u64::from(len)) as usize];
    black_box(opened.checkpoints(0, frame).unwrap().len())
}

/// The written record with a density overview in the shape of a long capture's in place of its
/// own: for each analysis three rows, each its items with no parent counted in 60,000 buckets over
/// 300,000 at shift 6, and a few conditions in the first.
fn to_overview(ladder: bool) -> (Vec<u8>, rec::Expect, Schema, bool) {
    let (r, recipe, reg) = to_write(());
    let w = written(&r, &recipe, &reg);
    let count = |of, buckets| rec::Count { of, buckets };
    let density: Vec<rec::Density> = (0..w.head.analyses.len() as u64)
        .map(|a| {
            let rows = (0..3u64).map(|c| {
                let buckets = (0..60_000u64).map(|k| (k * 5 + c, (k + a) % 9 + 1));
                let mut counts = vec![count(rec::CountOf::Tops, buckets.collect())];
                if c == 0 {
                    let marked = (0..20).map(|k| (k * 15_000 + a, 1)).collect();
                    counts.push(count(rec::CountOf::Conditions, marked));
                }
                rec::RowDensity {
                    row: c as u8,
                    shift: 6,
                    counts,
                }
            });
            rec::Density {
                rows: rows.collect(),
            }
        })
        .collect();
    let (payload, _) = rec::payload(&w.head, &density, &w.chains).unwrap();
    (rec::record(&payload), expect(&r), three_rows(), ladder)
}

/// The schema of an analysis of `to_overview`'s rows: a kind in each.
fn three_rows() -> Schema {
    Schema::new(
        (0..3)
            .map(|row| KindDecl::new(format!("k{row}")).with_row(row))
            .collect(),
    )
}

#[library_benchmark]
#[bench::ladder(args = (true,), setup = to_overview)]
#[bench::finest(args = (false,), setup = to_overview)]
fn record_overview((bytes, e, schema, ladder): (Vec<u8>, rec::Expect, Schema, bool)) -> u64 {
    let opened = rec::Opened::open_whole(&bytes, &e).unwrap();
    let none = BTreeMap::new();
    let mut items = 0;
    for k in 0..opened.densities() {
        let d = opened.density(k).unwrap().unwrap();
        let built = match ladder {
            true => Density::overview(&schema, &d, &none, &Mapping::IDENTITY),
            false => Density::overview_finest(&schema, &d, &none, &Mapping::IDENTITY),
        };
        items += built.items();
    }
    black_box(items)
}

/// A host bound with the recipe, its forward pass not run, window chains taking every turn they
/// can; the record read on it; a window in the recording's middle, and the checkpoint a reader
/// takes for it with its frame's bytes.
fn to_restore(_: ()) -> (Host, Reading, Span, At, Vec<u8>) {
    let (r, recipe, reg) = to_write(());
    let w = written(&r, &recipe, &reg);
    let mut o = HostOptions::default();
    o.window_turns = usize::MAX;
    let h = recipe
        .bind(&reg, &r, recipe::window(&r), &[], o)
        .unwrap()
        .host;
    let reading = Reading::new(
        rec::Opened::open_whole(&w.record, &expect(&r)).unwrap(),
        &h,
        &recipe,
    );
    let root = h.index("swd").unwrap();
    let start = r.length() as Tick / 2;
    let at = reading
        .latest_at(root, start)
        .expect("a checkpoint at or before the window");
    let (offset, len) = reading.opened.frame_at(at.frame).unwrap();
    let frame = w.record[offset as usize..(offset + u64::from(len)) as usize].to_vec();
    let window = Span {
        start,
        end: start + WINDOW,
    };
    (h, reading, window, at, frame)
}

fn restored(h: &mut Host, reading: &Reading, window: Span, at: At, frame: &[u8]) -> Derived {
    let root = h.index("swd").unwrap();
    reading.derive(h, root, window, at, frame).unwrap()
}

#[library_benchmark]
#[bench::swd(args = ((),), setup = to_restore)]
fn record_restore((mut h, reading, window, at, frame): (Host, Reading, Span, At, Vec<u8>)) -> Host {
    black_box(restored(&mut h, &reading, window, at, &frame));
    h
}

#[library_benchmark]
#[bench::swd(args = ((),), setup = to_restore, teardown = holds_transfers)]
fn record_derive(
    (mut h, reading, window, at, frame): (Host, Reading, Span, At, Vec<u8>),
) -> (Host, Derived, Span) {
    let d = restored(&mut h, &reading, window, at, &frame);
    h.run_until(|h| h.window_settled(d.window)).unwrap();
    (h, d, window)
}

/// That the window chain decoded transfers in its window, so the count is of a derive that did.
fn holds_transfers((h, d, window): (Host, Derived, Span)) {
    let run = h.window_run(d.window, h.index("swd").unwrap()).unwrap();
    let inside = (run.store().items().values())
        .filter(|i| i.parent.is_none() && window.start <= i.start && i.start < window.end)
        .count();
    assert!(inside >= 8, "{inside} transfers in the window");
}

const CJTAG: &str = r#"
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
"#;

/// The TDO threshold past the scans' 50 ns TDO elements: every Scan Packet names no driver.
const CJTAG_CHANGED: &str = "settings = { tdo_at_least = \"60 ns\" }";

/// cJTAG's wires over 2,000 DR scans, with the record of `CJTAG` placed in the file.
fn cjtag_recorded() -> Vec<u8> {
    let (lines, end) = cjtag_wires(2_000);
    let names = ["TCKC", "TMSC"];
    let declared = digital_declaration(&names, CJTAG_WIRES_HZ, "t", 6);
    let file = digital_file(declared, &lines, end);
    let r = Arc::new(Recording::open(Arc::new(file.clone()), Cache::new(8 << 20)).unwrap());
    let w = written(&r, &Recipe::parse(CJTAG).unwrap(), &registry());
    let footer = Footer::parse(&file, file.len() as u64).unwrap();
    let (at, len) = (footer.trailer.footer_offset, footer.trailer.footer_len);
    let footer_record = &file[at as usize..(at + u64::from(len)) as usize];
    let fetch = |at: u64, len: u32| -> Result<Vec<u8>, DecodeError> {
        Ok(file[at as usize..at as usize + len as usize].to_vec())
    };
    let placed =
        auxiliary::place_decode_record(footer_record, &footer, Some(&w.record), fetch).unwrap();
    let mut out = file[..placed.keep as usize].to_vec();
    out.extend_from_slice(&placed.tail);
    out
}

/// Whether each chain of `r` draws `asked`'s window exact.
fn exact(r: &Running, asked: &Asked) -> bool {
    let w = &asked.window;
    (0..r.lanes.len())
        .filter(|&k| r.lanes[k].reads.is_none() && !r.summary_chain(k))
        .all(|k| {
            (r.chains[k].drawn.as_ref())
                .is_some_and(|c| !c.provisional && c.axis.start <= w.start && w.end <= c.axis.end)
        })
}

/// Steps `r`, as a view's worker does, until it draws `asked`'s window exact.
fn until_exact(r: &mut Running, asked: &Asked) {
    r.ask(asked).unwrap();
    while !exact(r, asked) {
        let ran = r.host.step().unwrap();
        let moved = r.after_step();
        assert!(ran || moved, "the window never drew exact");
    }
}

/// `CJTAG` bound over the recorded file as a view binds it, its window drawn from the record: the
/// decode, the window, and the change of the TDO threshold.
fn to_change(_: ()) -> (Running, Asked, Change) {
    let file = Arc::new(cjtag_recorded());
    let open = move || -> Result<Arc<Recording>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Arc::new(Recording::open(
            file.clone(),
            Cache::new(64 << 20),
        )?))
    };
    let recipe = Recipe::parse(CJTAG).unwrap();
    let mut r = Running::bind(&open, &registry(), &recipe, &DecodeOptions::default()).unwrap();
    let middle = r.recording.length() / 2;
    let asked = Asked {
        window: middle..middle + 6_000,
        width: 1400.0,
        per_second: 1e9,
    };
    until_exact(&mut r, &asked);
    let changed = CJTAG.replacen(
        "inputs = { TCKC = \"TCKC\", TMSC = \"TMSC\" }",
        &format!("inputs = {{ TCKC = \"TCKC\", TMSC = \"TMSC\" }}\n{CJTAG_CHANGED}"),
        1,
    );
    let change = match r.recipe_changes(&recipe, &Recipe::parse(&changed).unwrap()) {
        Ok(Taking::Changes(mut c)) if c.len() == 1 => c.pop().unwrap(),
        _ => panic!("not one change of settings"),
    };
    (r, asked, change)
}

#[library_benchmark]
#[bench::cjtag(args = ((),), setup = to_change, teardown = drew_packets)]
fn record_change((mut r, asked, change): (Running, Asked, Change)) -> (Running, Asked) {
    let (mut recipe, mut refused) = (Recipe::parse(CJTAG).unwrap(), None);
    let rebound = r.apply(change, &mut recipe, &mut refused, &registry());
    assert!(rebound.is_none() && refused.is_none(), "{refused:?}");
    until_exact(&mut r, &asked);
    (r, asked)
}

/// That the window drew Scan Packets after the change, none of them naming a driver, so the count
/// is of a change that took and a window that drew.
fn drew_packets((r, asked): (Running, Asked)) {
    let w = &asked.window;
    let source = r.source(0, w);
    let packets: Vec<_> = (source.store.items().values())
        .filter(|i| i.id.kind == escapement_tickwave_decoders::cjtag::PACKET)
        .filter(|i| w.start <= i.start && i.start < w.end)
        .collect();
    assert!(
        packets.len() >= 20,
        "{} Scan Packets in the window",
        packets.len()
    );
    assert!(
        packets
            .iter()
            .all(|p| p.fields.iter().all(|f| f.driver.is_none())),
        "a Scan Packet naming a driver"
    );
}

library_benchmark_group!(
    name = decode_record,
    benchmarks = [
        record_write,
        record_open,
        record_overview,
        record_restore,
        record_derive,
        record_change
    ]
);

main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = decode_record
);
