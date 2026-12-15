//! A persistence view's fold, as instructions and estimated cycles under Callgrind: the `Persist`
//! capture's 10,000 rises of a jittered clock, the clock itself and an analog channel ringing at
//! each edge folded around them, a line through its samples, into a fixed grid of 200 columns.
//! Cold from the recording just opened, so the fold decodes its blocks, and warm with them in its
//! cache.
use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_bench::Capture;
use escapement_tickwave_view::persistence::{Fold, Grid, Persistence, Progress, RowGrid};
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{Bytes, Cache, Recording};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const DIR: &str = env!("CARGO_TARGET_TMPDIR");

/// The recording, with a sidecar of one table: D0 and A around D0's rises, from −10 ns to 40 ns.
fn table() -> (Recording, Persistence) {
    let bytes: Arc<dyn Bytes> = Arc::new(std::fs::read(Capture::Persist.path(DIR)).unwrap());
    let rec = Recording::open(bytes, Cache::new(256 << 20)).unwrap();
    let id = rec.content_id().unwrap();
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[persistence]]\nid = \"eye\"\nanchor = \"D0:rise\"\naround = \"-10ns..40ns\"\n\
         traces = [{{ channel = \"D0\" }}, {{ channel = \"A\" }}]\n"
    );
    let rec = rec.with_sidecar(&hand, &[]).unwrap();
    let p = rec.persistences().unwrap().remove(0);
    (rec, p)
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

fn folded(rec: &Recording, p: &Persistence) -> Fold {
    let mut fold = Fold::new(p, grid()).unwrap();
    let cancel = AtomicBool::new(false);
    while fold.step(rec, u64::MAX, &cancel).unwrap() != Progress::Complete {}
    assert_eq!(fold.folded(0), 10_000);
    fold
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

library_benchmark_group!(name = persist_group, benchmarks = [fold]);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = persist_group
);
