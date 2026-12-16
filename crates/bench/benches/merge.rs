//! A merge of two recordings, as `tickwave merge` makes one, from files in memory to a file in
//! memory at zstd level 1: two lines of 1.5 million edges each, as they are and each placed by an
//! edge 18 ms in, and two of the bench crate's clocks as they are and with V, I and P overlaid.
//! Each of those copies its inputs' blocks. The lines and the clocks as the viewer's Add previews
//! them, their bundled annotations left out. And the lines and the clocks each stretched by 1 ppm,
//! which encodes every channel from its items.
//! And an edge anchor's search alone, 18 ms into the 46 blocks of a line and 1 ms in: a merge
//! refused once input 1's edge is found, against one refused before any search. As instructions
//! and estimated cycles under Callgrind.
use std::hint::black_box;
use std::io::Cursor;
use std::sync::Arc;

use escapement_tickwave_bench::Capture;
use escapement_tickwave_import::convert::{Pass, Progress, Step};
use escapement_tickwave_import::merge::{
    Anchor, Error, Input, InputSettings, Merged, Settings, merge,
};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const DIR: &str = env!("CARGO_TARGET_TMPDIR");

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

fn read(capture: Capture) -> Arc<[u8]> {
    std::fs::read(capture.path(DIR)).unwrap().into()
}

/// `bytes` merged with itself as `inputs` and `overlay` say.
fn merged(bytes: &Arc<[u8]>, inputs: Vec<InputSettings>, overlay: bool) -> Result<Merged, Error> {
    let open = || {
        Ok(vec![
            Input::read(Arc::new(Arc::clone(bytes)), "a")?,
            Input::read(Arc::new(Arc::clone(bytes)), "b")?,
        ])
    };
    let settings = Settings {
        inputs,
        level: 1,
        overlay,
        ..Settings::default()
    };
    merge(&open, &settings, &Quiet, &mut Cursor::new(Vec::new()))
}

/// Each input anchored on `channel`'s first rise at or after `from`.
fn anchored(channels: [&str; 2], from: &str) -> Vec<InputSettings> {
    (channels.iter())
        .map(|&channel| InputSettings {
            anchor: Some(Anchor::Edge {
                channel: channel.into(),
                rise: true,
                from: Some(from.into()),
            }),
            ..InputSettings::default()
        })
        .collect()
}

#[library_benchmark]
#[bench::jittered(args = (Capture::Jittered,), setup = read)]
#[bench::clocks(args = (Capture::Clock,), setup = read)]
fn plain(bytes: Arc<[u8]>) {
    black_box(merged(&bytes, Vec::new(), false).unwrap());
}

// As the viewer's Add previews a merge: every channel of each, none of their annotations.
#[library_benchmark]
#[bench::jittered(args = (Capture::Jittered,), setup = read)]
#[bench::clocks(args = (Capture::Clock,), setup = read)]
fn preview(bytes: Arc<[u8]>) {
    let unbundled = |stem: &str| -> Result<Input, Error> {
        let mut input = Input::read(Arc::new(Arc::clone(&bytes)), stem)?;
        input.bundled = None;
        Ok(input)
    };
    let open = || Ok(vec![unbundled("a")?, unbundled("b")?]);
    let settings = Settings {
        level: 1,
        ..Settings::default()
    };
    black_box(merge(&open, &settings, &Quiet, &mut Cursor::new(Vec::new())).unwrap());
}

#[library_benchmark]
#[bench::jittered(args = (Capture::Jittered,), setup = read)]
fn at_an_edge(bytes: Arc<[u8]>) {
    black_box(merged(&bytes, anchored(["D0", "D0"], "18ms"), false).unwrap());
}

#[library_benchmark]
#[bench::clocks(args = (Capture::Clock,), setup = read)]
fn overlaid(bytes: Arc<[u8]>) {
    let merged = merged(&bytes, Vec::new(), true).unwrap();
    assert!(merged.sidecar.is_some());
    black_box(merged);
}

// Both inputs stretched by 1 ppm: no channel copies.
#[library_benchmark]
#[bench::jittered(args = (Capture::Jittered,), setup = read)]
#[bench::clocks(args = (Capture::Clock,), setup = read)]
fn re_encoded(bytes: Arc<[u8]>) {
    let stretched = || InputSettings {
        stretch: Some("+1ppm".into()),
        ..InputSettings::default()
    };
    black_box(merged(&bytes, vec![stretched(), stretched()], false).unwrap());
}

// Input 1's edge found, then input 2 refused: it has no channel X.
#[library_benchmark]
#[bench::far(args = (Capture::Jittered,), setup = read)]
fn searched(bytes: Arc<[u8]>) {
    let refused = merged(&bytes, anchored(["D0", "X"], "18ms"), false).err();
    assert!(matches!(refused, Some(Error::NoAnchor { input: 2, .. })));
    black_box(refused);
}

#[library_benchmark]
#[bench::near(args = (Capture::Jittered,), setup = read)]
fn searched_near(bytes: Arc<[u8]>) {
    let refused = merged(&bytes, anchored(["D0", "X"], "1ms"), false).err();
    assert!(matches!(refused, Some(Error::NoAnchor { input: 2, .. })));
    black_box(refused);
}

// Input 1 refused before any block is read: what a search's count sits on.
#[library_benchmark]
#[bench::jittered(args = (Capture::Jittered,), setup = read)]
fn refused(bytes: Arc<[u8]>) {
    let refused = merged(&bytes, anchored(["X", "X"], "18ms"), false).err();
    assert!(matches!(refused, Some(Error::NoAnchor { input: 1, .. })));
    black_box(refused);
}

library_benchmark_group!(
    name = merge_group,
    benchmarks = [
        plain,
        preview,
        at_an_edge,
        overlaid,
        re_encoded,
        searched,
        searched_near,
        refused
    ]
);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = merge_group
);
