//! Reading zips as tickwave's readers do: every file of the largest fixture zip unzipped, and the
//! largest fixture sigrok `.sr` (a zip) read, as instructions and estimated cycles under Callgrind.
use std::hint::black_box;
use std::sync::Arc;

use escapement_tickwave_import::input::Input;
use escapement_tickwave_import::sigrok;
use escapement_tickwave_import::zipped::{Data, Limits, Zipped};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

fn read(path: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

// Its directory read, a stored file read in place, a deflated one inflated.
#[library_benchmark]
#[bench::set(args = ("web/fixtures/zip/set.zip",), setup = read)]
fn unzip(bytes: Vec<u8>) {
    let input: Arc<dyn Input> = Arc::new(bytes);
    let mut zipped = Zipped::open(Arc::clone(&input), &|_| true, Limits::default()).unwrap();
    let mut n = 0;
    for entry in zipped.entries().to_vec() {
        match entry.data {
            Data::Stored { start } => {
                let mut bytes = vec![0; entry.size as usize];
                input.read_at(start, &mut bytes);
                n += bytes.len();
            }
            Data::Deflated => zipped
                .inflate(&entry, &mut |chunk| n += chunk.len())
                .unwrap(),
        }
    }
    black_box(n);
}

#[library_benchmark]
#[bench::markers(args = ("testdata/import/markers-1000.sr",), setup = read)]
fn sr(bytes: Vec<u8>) {
    black_box(sigrok::read_bytes(bytes, "markers-1000.sr").unwrap());
}

library_benchmark_group!(name = zips, benchmarks = [unzip, sr]);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = zips
);
