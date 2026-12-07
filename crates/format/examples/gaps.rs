//! Writes web/fixtures/leading-gap.tickwave and middle-gap.tickwave: two digital channels, one
//! whose level is not known from the capture's start, as a moved or trimmed channel's is, and one
//! with a gap in the middle; and paged-gaps.tickwave, whose A has so many gaps that its list is in
//! pages. Run from the repository:
//!
//!     cargo run -p escapement-tickwave-format --example gaps -- web/fixtures

use std::path::PathBuf;

use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::{Gap, Ratio};
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

const LENGTH: i64 = 1_000_000;

/// A writer for two digital channels, A and B, at 1 GS/s.
fn writer() -> Writer {
    let channel = |name: &str| {
        DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
            .with_source_name(name.to_lowercase())
    };
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let declaration = Declaration::new(
        timebase,
        vec![channel("A"), channel("B")],
        vec![SourceHeader::new(
            SourceFormat::Other("crafted".into()),
            timebase,
        )],
    )
    .with_overview_shift(12);
    Writer::new(declaration, WriteOptions::default()).unwrap()
}

/// `w`'s file, finished at 1 ms.
fn finish(mut w: Writer) -> Vec<u8> {
    let mut out = w.take_output();
    out.extend(
        w.finish(LENGTH, &[LENGTH, LENGTH], Finish::default())
            .unwrap()
            .tail,
    );
    out
}

/// Two digital channels at 1 GS/s over 1 ms. A has `gap`, then a clock of 10 µs periods from
/// 400 µs; B is known throughout, with one pulse from 100 to 200 µs.
fn write(gap: Gap) -> Vec<u8> {
    let mut w = writer();
    // The writer takes a gap where the items reach it; no edge lies in `from..=to`.
    let (from, to) = (gap.from, gap.to);
    let mut gap = Some(gap);
    let mut b = [100_000, 200_000].into_iter().peekable();
    for t in (400_000..LENGTH).step_by(5_000) {
        while let Some(&e) = b.peek().filter(|&&e| e < t) {
            w.edge(1, e).unwrap();
            b.next();
        }
        if let Some(g) = gap.filter(|g| g.from <= t) {
            w.gap(0, g).unwrap();
            gap = None;
        }
        if (from..=to).contains(&t) {
            continue;
        }
        w.edge(0, t).unwrap();
    }
    finish(w)
}

/// Two digital channels at 1 GS/s over 1 ms. A is a clock of 4 µs periods, rising at 4 j µs for
/// j from 1 to 249 and falling 2 µs later, not known from 0.5 to 1.5 µs into cycle j for each odd
/// j up to 199, and high after: 100 gaps, past the 64 a header lists inline, so they are in pages.
/// B is known throughout, with one pulse from 100 to 200 µs.
fn paged() -> Vec<u8> {
    let mut w = writer();
    for j in 1..250 {
        let rise = 4_000 * j;
        if rise == 100_000 || rise == 200_000 {
            w.edge(1, rise).unwrap();
        }
        w.edge(0, rise).unwrap();
        if j % 2 == 1 && j < 200 {
            w.gap(0, (rise + 500, rise + 1_500, true).into()).unwrap();
        }
        w.edge(0, rise + 2_000).unwrap();
    }
    finish(w)
}

fn main() {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("the directory to write into"),
    );
    for (name, gap) in [
        // Known from 300 µs, high there; the clock starts at 400 µs.
        ("leading-gap", (0, 300_000, true).into()),
        // Not known from 600 to 700 µs, high after.
        ("middle-gap", (600_000, 700_000, true).into()),
    ] {
        std::fs::write(dir.join(format!("{name}.tickwave")), write(gap)).unwrap();
        println!("{name}.tickwave");
    }
    std::fs::write(dir.join("paged-gaps.tickwave"), paged()).unwrap();
    println!("paged-gaps.tickwave");
}
