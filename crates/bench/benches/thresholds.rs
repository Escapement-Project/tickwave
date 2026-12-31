//! The edges of an analog channel at two levels, as a conversion works a digital channel out: a
//! slow wave with noise on it, 1 M samples that cross one level again and again, and that go from
//! one level to another once in each half of a wave. As instructions and estimated cycles under
//! Callgrind.
use std::hint::black_box;

use escapement_tickwave_format::model::{Analog, Ratio, Samples};
use escapement_tickwave_import::thresholds::Crossings;
use escapement_tickwave_look::thresholds::Thresholds;
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const SAMPLES: i64 = 1_000_000;
const PERIOD: i64 = 8;

fn noisy(low: f64, high: f64) -> (Thresholds, Analog, Vec<f64>) {
    let mut rng = fastrand::Rng::with_seed(1);
    let values = (0..SAMPLES)
        .map(|i| (i as f64 / 1000.0).sin() + rng.f64() * 0.2 - 0.1)
        .collect();
    let times = Analog {
        unit: String::new(),
        first: 0,
        phase: None,
        period: Ratio::integer(PERIOD as u64).unwrap(),
        count: SAMPLES as u64,
        breaks: Vec::new(),
        lost_before: 0,
        lost_after: 0,
        significant: None,
        samples: Samples::F64(Box::new(std::iter::empty())),
    };
    (Thresholds { low, high }, times, values)
}

#[library_benchmark]
#[bench::one_level(args = (0.0, 0.0), setup = noisy)]
#[bench::two_levels(args = (-0.5, 0.5), setup = noisy)]
fn edges((at, times, values): (Thresholds, Analog, Vec<f64>)) {
    let readings = Box::new(values.into_iter());
    let crossings = Crossings::new(at, &times, readings, 0..SAMPLES * PERIOD);
    black_box(crossings.count().count);
}

library_benchmark_group!(name = thresholds, benchmarks = [edges]);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = thresholds
);
