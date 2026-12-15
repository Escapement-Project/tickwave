//! A sidecar's persistence views read and held to the recording: `persistence_sidecar`'s 64
//! tables, the most a file holds, over the `Clock` capture's header. From TOML, as the CLI and
//! egui read a hand-written file, and from the JSON a page's reader hands over. As instructions
//! and estimated cycles under Callgrind.
use std::hint::black_box;

use escapement_tickwave_bench::{Capture, persistence_sidecar};
use escapement_tickwave_format::annotations::{persistences, persistences_json};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::Header;
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const DIR: &str = env!("CARGO_TARGET_TMPDIR");

#[derive(Clone, Copy, Debug)]
enum As {
    Toml,
    Json,
}

/// The sidecar's text as `as_` gives it, and the header it is held to.
fn sidecar(as_: As) -> (As, String, Header) {
    let file = std::fs::read(Capture::Clock.path(DIR)).unwrap();
    let header = Footer::parse_file(&file).unwrap().header;
    let toml = persistence_sidecar(&header.content_id.to_string());
    let text = match as_ {
        As::Toml => toml,
        As::Json => {
            serde_json::to_string(&toml::from_str::<serde_json::Value>(&toml).unwrap()).unwrap()
        }
    };
    (as_, text, header)
}

#[library_benchmark]
#[bench::toml(args = (As::Toml,), setup = sidecar)]
#[bench::json(args = (As::Json,), setup = sidecar)]
fn parse((as_, text, header): (As, String, Header)) {
    let (kept, problems) = match as_ {
        As::Toml => persistences(&text, &[], &header),
        As::Json => persistences_json(&text, &[], &header),
    };
    assert_eq!((kept.len(), problems.len()), (64, 0));
    black_box(kept);
}

library_benchmark_group!(name = persistence_group, benchmarks = [parse]);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = persistence_group
);
