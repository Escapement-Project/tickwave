//! Edges read back: every block of a recording's chosen digital channels through
//! `Footer::decode_block`, from the file's bytes in memory, a channel's blocks in order and the
//! channels one after another, as instructions and estimated cycles under Callgrind. Each case
//! checks the edges it read, their count and a checksum over (channel, tick) that takes them in any
//! order, against the edges the recording was written from.
//!
//! - `irregular`: one line, an edge every 1 to 127 ticks.
//! - `shared`: eight lines over the same timestamps, the first of them `irregular`'s line, most
//!   timestamps holding edges of several.
//! - `selected`: one line of those eight.
//! - `clock`: a clock's line, an edge every 96 ticks.
//! - `swd`: SWD's SWCLK and SWDIO.
use std::hint::black_box;

use escapement_tickwave_bench::{
    Capture, DIO0, SHARED_LINES, clock_edges, lines_of, stamps, swd_long_lines,
};
use escapement_tickwave_format::decode::{BlockChannel, Index};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const DIR: &str = env!("CARGO_TARGET_TMPDIR");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Digest {
    edges: u64,
    checksum: u64,
}

/// Adds an edge to `digest`. Out of line, so a profile shows its share apart from the decoder's.
#[inline(never)]
fn collect(digest: &mut Digest, channel: usize, tick: i64) {
    digest.edges += 1;
    let key =
        (tick as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ ((channel as u64 + 1) * 0x1031_b9eb);
    digest.checksum = digest.checksum.wrapping_add(key);
}

#[derive(Clone, Copy, Debug)]
enum Case {
    Irregular,
    Shared,
    Selected,
    Clock,
    Swd,
}

/// A recording's bytes and index, the channels to read and the digest of their edges as written.
struct Scan {
    file: Vec<u8>,
    index: Index,
    channels: Vec<usize>,
    expected: Digest,
}

fn scanned(case: Case) -> Scan {
    let (capture, lines): (Capture, Vec<(usize, Vec<i64>)>) = match case {
        Case::Irregular => (Capture::Irregular, numbered(lines_of(&stamps(), 1))),
        Case::Shared => (Capture::Shared, numbered(lines_of(&stamps(), SHARED_LINES))),
        Case::Selected => (
            Capture::Shared,
            vec![(1, lines_of(&stamps(), 2).swap_remove(1))],
        ),
        Case::Clock => (Capture::Clock, vec![(DIO0, clock_edges().collect())]),
        Case::Swd => (Capture::SwdLong, numbered(swd_long_lines().0.into())),
    };
    let file = std::fs::read(capture.path(DIR)).unwrap();
    let index = Index::of_file(&file).unwrap();
    let mut expected = Digest::default();
    for (c, edges) in &lines {
        for &t in edges {
            collect(&mut expected, *c, t);
        }
    }
    let channels = lines.iter().map(|l| l.0).collect();
    Scan {
        file,
        index,
        channels,
        expected,
    }
}

/// Each line with its channel, from 0.
fn numbered(lines: Vec<Vec<i64>>) -> Vec<(usize, Vec<i64>)> {
    lines.into_iter().enumerate().collect()
}

#[library_benchmark]
#[bench::irregular(args = (Case::Irregular,), setup = scanned)]
#[bench::shared(args = (Case::Shared,), setup = scanned)]
#[bench::selected(args = (Case::Selected,), setup = scanned)]
#[bench::clock(args = (Case::Clock,), setup = scanned)]
#[bench::swd(args = (Case::Swd,), setup = scanned)]
fn scan(s: Scan) -> Scan {
    let mut digest = Digest::default();
    for &c in &s.channels {
        for block in &s.index.blocks[c] {
            let at = block.row.offset as usize;
            let frame = &s.file[at..at + block.row.length as usize];
            let decoded = s.index.footer.decode_block(c, block, frame).unwrap();
            let BlockChannel::Digital { edges, .. } = decoded.data else {
                panic!("channel {c} is not digital");
            };
            for t in edges {
                collect(&mut digest, c, t);
            }
        }
    }
    assert_eq!(black_box(digest), s.expected, "the edges read back");
    s
}

library_benchmark_group!(name = scans, benchmarks = [scan]);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = scans
);
