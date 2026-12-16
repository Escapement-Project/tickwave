//! A persistence view's fold, as instructions and estimated cycles under Callgrind: the `Persist`
//! capture's 10,000 rises of a jittered clock, the clock itself and an analog channel ringing at
//! each edge folded around them, a line through its samples, into a fixed grid of 200 columns.
//! Cold from the recording just opened, so the fold decodes its blocks, and warm with them in its
//! cache. Then each kind of row alone, warm: the clock in 1,000 columns, its level lines about 240
//! columns long; the analog channel in 1,000 columns, a line through its 13 samples about each
//! rise; and over 1 µs in 200 columns, each column's least and greatest of its 253 samples. And
//! the decode worker's image of the first fold, 1,000 columns by 224 rows.
use std::hint::black_box;
use std::io;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_bench::Capture;
use escapement_tickwave_decode_wasm::bytes::{Fetch, Held};
use escapement_tickwave_decode_wasm::persist::Persist;
use escapement_tickwave_view::format::annotations;
use escapement_tickwave_view::format::decode::Footer;
use escapement_tickwave_view::persistence::{Fold, Grid, Persistence, Progress, RowGrid};
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{Bytes, Cache, Recording};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const DIR: &str = env!("CARGO_TARGET_TMPDIR");

/// The sidecar of one table around D0's rises, its traces and window `body` gives.
fn sidecar(id: &str, body: &str) -> String {
    format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[persistence]]\nid = \"eye\"\nanchor = \"D0:rise\"\n{body}"
    )
}

const BOTH: &str =
    "around = \"-10ns..40ns\"\ntraces = [{ channel = \"D0\" }, { channel = \"A\" }]\n";

/// The recording, with the table `body` gives.
fn table_of(body: &str) -> (Recording, Persistence) {
    let bytes: Arc<dyn Bytes> = Arc::new(std::fs::read(Capture::Persist.path(DIR)).unwrap());
    let rec = Recording::open(bytes, Cache::new(256 << 20)).unwrap();
    let hand = sidecar(&rec.content_id().unwrap().to_string(), body);
    let rec = rec.with_sidecar(&hand, &[]).unwrap();
    let p = rec.persistences().unwrap().remove(0);
    (rec, p)
}

/// The recording, with a sidecar of one table: D0 and A around D0's rises, from −10 ns to 40 ns.
fn table() -> (Recording, Persistence) {
    table_of(BOTH)
}

/// D0's row 16 pixels high, A's 64 on 0 to 4 V.
fn grid() -> Grid {
    let a = ValueRange { lo: 0.0, hi: 4.0 };
    let rows = vec![
        RowGrid::new(0, 16, vec![]),
        RowGrid::new(16, 64, vec![Some(a)]),
    ];
    Grid::new(-10..40, 200, rows)
}

fn fold_into(rec: &Recording, p: &Persistence, grid: Grid) -> Fold {
    let mut fold = Fold::new(p, grid).unwrap();
    let cancel = AtomicBool::new(false);
    while fold.step(rec, u64::MAX, &cancel).unwrap() != Progress::Complete {}
    assert_eq!(fold.folded(0), 10_000);
    fold
}

fn folded(rec: &Recording, p: &Persistence) -> Fold {
    fold_into(rec, p, grid())
}

fn cold() -> (Recording, Persistence) {
    table()
}

/// `cold`'s, folded once, so its blocks are in the cache.
fn warm() -> (Recording, Persistence) {
    let (rec, p) = table();
    folded(&rec, &p);
    (rec, p)
}

#[library_benchmark]
#[bench::cold(setup = cold)]
#[bench::warm(setup = warm)]
fn fold((rec, p): (Recording, Persistence)) {
    black_box(folded(&rec, black_box(&p)));
}

/// One kind of row alone.
#[derive(Clone, Copy, Debug)]
enum Rows {
    /// D0 in 1,000 columns over −10 ns to 40 ns.
    Digital,
    /// A in 1,000 columns over −10 ns to 40 ns: a line through its samples.
    Line,
    /// A in 200 columns over −10 ns to 1 µs: each column's least and greatest sample.
    Columns,
}

impl Rows {
    fn body(self) -> &'static str {
        match self {
            Rows::Digital => "around = \"-10ns..40ns\"\ntraces = [{ channel = \"D0\" }]\n",
            Rows::Line => "around = \"-10ns..40ns\"\ntraces = [{ channel = \"A\" }]\n",
            Rows::Columns => "around = \"-10ns..1us\"\ntraces = [{ channel = \"A\" }]\n",
        }
    }

    fn grid(self) -> Grid {
        let a = ValueRange { lo: 0.0, hi: 4.0 };
        match self {
            Rows::Digital => Grid::new(-10..40, 1000, vec![RowGrid::new(0, 16, vec![])]),
            Rows::Line => Grid::new(-10..40, 1000, vec![RowGrid::new(0, 64, vec![Some(a)])]),
            Rows::Columns => Grid::new(-10..1000, 200, vec![RowGrid::new(0, 64, vec![Some(a)])]),
        }
    }
}

/// The table and grid `rows` gives, folded once, so its blocks are in the cache.
fn rows_warm(rows: Rows) -> (Rows, Recording, Persistence) {
    let (rec, p) = table_of(rows.body());
    fold_into(&rec, &p, rows.grid());
    (rows, rec, p)
}

#[library_benchmark]
#[bench::digital(args = (Rows::Digital,), setup = rows_warm)]
#[bench::line(args = (Rows::Line,), setup = rows_warm)]
#[bench::columns(args = (Rows::Columns,), setup = rows_warm)]
fn row((rows, rec, p): (Rows, Recording, Persistence)) {
    black_box(fold_into(&rec, black_box(&p), rows.grid()));
}

/// A file in memory, as the decode worker reads one.
struct Served(Vec<u8>);

impl Fetch for Served {
    fn fetch(&self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        let at = offset as usize;
        (self.0.get(at..at + len).map(<[u8]>::to_vec)).ok_or(io::ErrorKind::UnexpectedEof.into())
    }
}

/// The decode worker's fold of D0 and A, folded to its end: D0's row 24 pixels high and A's 200,
/// in 1,000 columns.
fn imaged() -> Persist {
    let file = std::fs::read(Capture::Persist.path(DIR)).unwrap();
    let header = Footer::parse_file(&file).unwrap().header;
    let (tables, problems) =
        annotations::persistences(&sidecar(&header.content_id.to_string(), BOTH), &[], &header);
    assert!(problems.is_empty(), "{problems:?}");
    let table = serde_json::to_string(&tables[0]).unwrap();
    let grid = r#"{"window": [-10, 40], "columns": 1000, "rows": [{"top": 0, "height": 24},
        {"top": 24, "height": 200, "values": [[0, 4]]}]}"#;
    let looks = r#"[{"rgb": [10, 20, 30], "dash": null}, {"rgb": [200, 80, 20], "dash": [2, 1]}]"#;
    let size = file.len() as u64;
    let held = Arc::new(Held::new(size, Box::new(Served(file)), 256 << 20));
    let mut p = Persist::new(held, Cache::new(256 << 20), &table, grid, looks).unwrap();
    p.give("{}").unwrap();
    loop {
        let state = p.step(&mut || true).unwrap();
        if state["complete"] == true {
            break;
        }
        assert!(
            state["waiting"].is_null() && state["refused"].is_null(),
            "{state}"
        );
    }
    p
}

#[library_benchmark]
#[bench::folded(setup = imaged)]
fn image(p: Persist) {
    black_box(black_box(&p).image());
}

library_benchmark_group!(name = persist_group, benchmarks = [fold, row, image]);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = persist_group
);
