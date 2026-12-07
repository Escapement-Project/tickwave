//! Writes long recordings for timing a view's reads of a span, written as a recorder writes them,
//! a block at a time. Nothing in them comes from a capture. Run from the repository, into a folder
//! outside it:
//!
//!     cargo run --release -p escapement-tickwave-format --example long -- DIR clock
//!     cargo run --release -p escapement-tickwave-format --example long -- DIR gaps
//!
//! - `clock.tickwave`: CLK, at 1 GS/s, 100,000,000 edges, one every 50 ticks give or take a tick,
//!   so periods of 98 to 102 ticks: 5 s of a 10 MHz clock with jitter.
//! - `gaps.tickwave`: D, at 1 GS/s, a period every 1,000 ticks for 1 s, rising at 100 into each
//!   and falling at 600, not known from 300 to 400 and high after: 1,000,000 gaps, its gap list in
//!   pages.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;

use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::{Gap, Ratio};
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

const CLOCK_EDGES: i64 = 100_000_000;
const PERIODS: i64 = 1_000_000;

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("the directory to write into"));
    let which = args.next().expect("clock or gaps");
    let (name, channel, length) = match which.as_str() {
        "clock" => ("clock", "CLK", CLOCK_EDGES * 50 + 50),
        "gaps" => ("gaps", "D", PERIODS * 1_000),
        other => panic!("clock or gaps, not {other}"),
    };
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let declaration = Declaration::new(
        timebase,
        vec![
            DeclaredChannel::new(channel.into(), DeclaredKind::digital(false))
                .with_source_name(channel.to_lowercase()),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("crafted".into()),
            timebase,
        )],
    )
    .with_overview_shift(12);
    // Blocks small enough that each lists its gaps within a page of them, as `verify` holds a
    // file to.
    let block_bytes = if which == "gaps" { 8 << 10 } else { 1 << 20 };
    let options = WriteOptions::default()
        .with_promise_with_items(true)
        .with_block_bytes(block_bytes);
    let mut w = Writer::new(declaration, options).unwrap();
    let path = dir.join(format!("{name}.tickwave"));
    let mut out = BufWriter::new(File::create(&path).unwrap());
    let drain = |w: &mut Writer, out: &mut BufWriter<File>| {
        out.write_all(&w.take_output()).unwrap();
    };
    if which == "clock" {
        // A tick either side of each edge's place, or none, from a xorshift of a fixed seed.
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        for k in 1..=CLOCK_EDGES {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            w.edge(0, k * 50 + (x % 3) as i64 - 1).unwrap();
            if k % 1_000_000 == 0 {
                drain(&mut w, &mut out);
            }
        }
    } else {
        for k in 0..PERIODS {
            let at = k * 1_000;
            w.edge(0, at + 100).unwrap();
            let gap = Gap {
                from: at + 300,
                to: at + 400,
                level: true,
            };
            w.gap(0, gap).unwrap();
            w.edge(0, at + 600).unwrap();
            if k % 10_000 == 0 {
                drain(&mut w, &mut out);
            }
        }
    }
    drain(&mut w, &mut out);
    let tail = w.finish(length, &[length], Finish::default()).unwrap().tail;
    out.write_all(&tail).unwrap();
    out.flush().unwrap();
    println!("{}", path.display());
}
