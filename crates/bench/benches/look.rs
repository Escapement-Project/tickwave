//! What a recording holds, told by `escapement-tickwave-look`, as instructions and estimated cycles
//! under Callgrind. `look` on a short SWD session, on a jittered clock's million edges, and on a
//! clock with an analog channel ringing at its edges; and `edges_only`, one pass over the same million
//! edges that does nothing with them. `look` makes two, so what the rules cost is the rest.
use std::hint::black_box;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_bench::Capture;
use escapement_tickwave_look::{Channel, look, pieces};
use escapement_tickwave_view::{Cache, Recording};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const DIR: &str = env!("CARGO_TARGET_TMPDIR");

fn open(path: impl AsRef<Path>) -> Recording {
    let bytes = std::fs::read(path).unwrap();
    Recording::open(Arc::new(bytes), Cache::new(8 << 20)).unwrap()
}

fn fixture() -> Recording {
    open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/identify-swd.tickwave"))
}

fn capture(capture: Capture) -> Recording {
    open(capture.path(DIR))
}

/// How many edges channel 0 has. Out of the bench's own function, whose closures Callgrind would leave
/// out of its count.
fn count(rec: &Recording) -> u64 {
    let mut edges = 0;
    let cancel = AtomicBool::new(false);
    pieces(rec, 0, &(0..rec.length()), &cancel, |p| {
        edges += u64::from(p.edge_ends);
    })
    .unwrap();
    edges
}

fn has_lengths(channel: &Channel) -> bool {
    matches!(channel, Channel::Digital(d) if !d.all.is_empty())
}

#[library_benchmark]
#[bench::swd(args = (), setup = fixture)]
#[bench::jittered(args = (Capture::Jittered,), setup = capture)]
#[bench::with_analog(args = (Capture::Persist,), setup = capture)]
fn look_at(rec: Recording) {
    let told = look(&rec, &[], &(0..rec.length()), &AtomicBool::new(false)).unwrap();
    assert!(told.channels.iter().any(has_lengths));
    black_box(told);
}

#[library_benchmark]
#[bench::jittered(args = (Capture::Jittered,), setup = capture)]
fn edges_only(rec: Recording) {
    let edges = count(&rec);
    assert!(edges > 900_000);
    black_box(edges);
}

library_benchmark_group!(name = look_group, benchmarks = [look_at, edges_only]);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = look_group
);
