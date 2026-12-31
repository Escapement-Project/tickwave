//! The digital channel two levels give of an analog one of 10 M samples, as a form draws it while a
//! level is dragged: `trace` over 1,600 columns, of the whole channel and of a stretch drawn from
//! its samples; and `count`, its edges in the whole channel. The channel is a slow wave, a clock
//! with both levels in every bucket, or one that reaches both and then rests between them for a
//! column and more, again and again: the level it rests at is in its samples alone. As instructions
//! and estimated cycles under Callgrind.
use std::hint::black_box;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Exact, IntCoding, SourceFormat,
    SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_look::thresholds::Thresholds;
use escapement_tickwave_look::{Crossings, Tails};
use escapement_tickwave_view::columns::Grid;
use escapement_tickwave_view::{Cache, Recording};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const SAMPLES: i64 = 10_000_000;
const COLUMNS: usize = 1600;

#[derive(Clone, Copy, Debug)]
enum Signal {
    Wave,
    Clock,
    Resting,
}

impl Signal {
    /// Sample `i`, in mV.
    fn at(self, i: i64, noise: i64) -> i64 {
        let near = match self {
            Self::Wave => 1650 + (1600.0 * (i as f64 / 160_000.0).sin()) as i64,
            Self::Clock => 3300 * (i / 10 % 2),
            // It moves by a sample in each, so its levels change on either side of a column's edge.
            Self::Resting => match i % 12_501 {
                0..10 => 0,
                10..20 => 3300,
                _ => 1650,
            },
        };
        near + 100 + noise
    }

    /// The recording, written once into Cargo's scratch directory.
    fn open(self) -> Recording {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{self:?}-10m.tickwave"));
        if !path.exists() {
            std::fs::write(&path, self.file()).unwrap();
        }
        let bytes = std::fs::read(path).unwrap();
        Recording::open(Arc::new(bytes), Cache::new(256 << 20)).unwrap()
    }

    fn file(self) -> Vec<u8> {
        let timebase = Ratio::integer(1_000_000).unwrap();
        let coding = AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, 1000)));
        let kind = DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), coding);
        let source = SourceHeader::new(SourceFormat::Other("bench".into()), timebase);
        let channels = vec![DeclaredChannel::new("A".into(), kind)];
        let declaration = Declaration::new(timebase, channels, vec![source]);
        // About 64 samples a bucket, as the converter's rule has it.
        let options = WriteOptions::default().with_level(1);
        let mut w = Writer::new(declaration.with_overview_shift(6), options).unwrap();
        let mut file = w.take_output();
        w.run(0, 0, 0).unwrap();
        let mut rng = fastrand::Rng::with_seed(1);
        for i in 0..SAMPLES {
            if i % 4096 == 0 {
                w.promise(i).unwrap();
            }
            w.sample(0, self.at(i, rng.i64(-50..50)) as u64).unwrap();
        }
        file.extend(w.take_output());
        file.extend(w.finish(SAMPLES, &[], Finish::default()).unwrap().tail);
        file
    }
}

/// The levels, the high one `dragged` from where it starts.
fn levels(dragged: f64) -> Thresholds {
    Thresholds {
        low: 1.1,
        high: 2.2 + dragged,
    }
}

fn cold(signal: Signal, samples: i64) -> (Recording, Tails, Grid) {
    let grid = Grid {
        x0: ((SAMPLES - samples) / 2) as f64,
        per: samples as f64 / COLUMNS as f64,
        count: COLUMNS,
    };
    (signal.open(), Tails::default(), grid)
}

/// `cold`'s, the trace drawn once at the levels before the drag.
fn warm(signal: Signal, samples: i64) -> (Recording, Tails, Grid) {
    let (rec, tails, grid) = cold(signal, samples);
    let cancel = AtomicBool::new(false);
    let crossings = Crossings::new(&rec, 0, levels(0.0), &tails, &cancel).unwrap();
    crossings.trace(&grid).unwrap();
    (rec, tails, grid)
}

// What it reads is given back, so it isn't dropped inside the count.
#[library_benchmark]
#[bench::wave(args = (Signal::Wave, SAMPLES), setup = warm)]
#[bench::clock(args = (Signal::Clock, SAMPLES), setup = warm)]
#[bench::resting(args = (Signal::Resting, SAMPLES), setup = warm)]
#[bench::resting_first(args = (Signal::Resting, SAMPLES), setup = cold)]
#[bench::wave_samples(args = (Signal::Wave, 100_000), setup = warm)]
#[bench::clock_samples(args = (Signal::Clock, 100_000), setup = warm)]
fn trace((rec, tails, grid): (Recording, Tails, Grid)) -> (Recording, Tails) {
    let cancel = AtomicBool::new(false);
    let crossings = Crossings::new(&rec, 0, levels(0.1), &tails, &cancel).unwrap();
    black_box(crossings.trace(&grid).unwrap());
    (rec, tails)
}

#[library_benchmark]
#[bench::wave(args = (Signal::Wave,), setup = Signal::open)]
#[bench::clock(args = (Signal::Clock,), setup = Signal::open)]
fn count(rec: Recording) -> Recording {
    let (tails, cancel) = (Tails::default(), AtomicBool::new(false));
    let crossings = Crossings::new(&rec, 0, levels(0.0), &tails, &cancel).unwrap();
    black_box(crossings.count(0..SAMPLES as u64).unwrap());
    rec
}

library_benchmark_group!(name = crossings, benchmarks = [trace, count]);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = crossings
);
