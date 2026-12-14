//! Writes web/fixtures/overlaid.tickwave: a synthetic recording of three supply rails, a load
//! current and an enable, whose channels a sidecar overlays (fixtures/overlaid.annotations.toml,
//! which web/scripts/generate.ts bundles into fixtures/overlaid.bundle.tickwave). Nothing in it
//! comes from a capture. Run from the repository:
//!
//!     cargo run -p escapement-tickwave-format --example overlaid -- web/fixtures
//!
//! - One source at 1 MHz, reading no file.
//! - V5, V3 and V1, rails of about 5, 3.3 and 1.8 V, and I, a load of 10 mA stepping to 120 mA
//!   while EN is high: `int` 16-bit unsigned codes in mV and in 0.1 mA, a sample every 10 ticks
//!   (100 kHz), 4,000 samples, from tick 0. Each rail sags while the load is on.
//! - EN, digital: high from 10 ms to 25 ms.
//! - P, derived: I × V3 in W, the integer product of the codes.

use std::path::PathBuf;

use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, Exact, IntCoding,
    SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

const PERIOD: i64 = 10;
const SAMPLES: u64 = 4000;
const LENGTH: i64 = PERIOD * SAMPLES as i64;
/// EN is high from here to there, in ticks.
const ON: (i64, i64) = (10_000, 25_000);

/// The codes of sample `i`: V5, V3 and V1 in mV, and I in 0.1 mA. A small ripple on each rail,
/// which sags by a twentieth of the load's step while the load is on.
fn codes(i: u64) -> [u64; 4] {
    let t = i as i64 * PERIOD;
    let on = (ON.0..ON.1).contains(&t);
    let ripple = (i * 7919) % 9;
    let sag = if on { 60 } else { 0 };
    [
        5000 - sag + ripple,
        3300 - sag / 2 + ripple,
        1800 - sag / 3 + ripple / 2,
        if on { 1200 } else { 100 } + (i * 104_729) % 7,
    ]
}

fn main() {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("the directory to write into"),
    );
    let timebase = Ratio::integer(1_000_000).unwrap();
    let int = |den| AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, den)));
    let analog = |name: &str, unit: &str, coding| {
        DeclaredChannel::new(
            name.into(),
            DeclaredKind::analog(unit.into(), Ratio::integer(PERIOD as u64).unwrap(), coding),
        )
        .with_source_name(name.to_lowercase())
    };
    let declaration = Declaration::new(
        timebase,
        vec![
            analog("V5", "V", int(1000)),
            analog("V3", "V", int(1000)),
            analog("V1", "V", int(1000)),
            analog("I", "A", int(10_000)),
            DeclaredChannel::new("EN".into(), DeclaredKind::digital(false))
                .with_source_name("en".into()),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("synthetic".into()),
            timebase,
        )],
    )
    .with_derived(vec![Derived::multiply("P", "W", "I", "V3")])
    .with_title(Some("Three supply rails and a load".into()))
    .with_overview_shift(4);

    let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
    for c in 0..4 {
        w.run(c, 0, 0).unwrap();
    }
    for i in 0..SAMPLES {
        let t = i as i64 * PERIOD;
        if t == ON.0 || t == ON.1 {
            w.edge(4, t).unwrap();
        }
        for (c, code) in codes(i).into_iter().enumerate() {
            w.sample(c, code).unwrap();
        }
    }
    let mut out = w.take_output();
    out.extend(w.finish(LENGTH, &[LENGTH], Finish::default()).unwrap().tail);
    let path = dir.join("overlaid.tickwave");
    std::fs::write(&path, &out).unwrap();
    println!("{}: {} bytes", path.display(), out.len());
}
