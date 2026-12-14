//! Drawing a window of a recording as `tickwave render` does, as instructions and estimated
//! cycles under Callgrind, at the render's defaults: 960 CSS px at 2 device px each, so 1,920
//! columns. Each set-up opens its recording afresh, so `scene` counts reading the blocks its window
//! needs, as the CLI meets them, with the layout and the drawing list; `svg` and `png` count each
//! writer alone, over a scene built in the set-up.
//!
//! - `scene`:
//!   - `short`: swd-wait-runs whole, its 2,598 edges read one by one;
//!   - `wide_*`: burst.tickwave's 20 million edges, the whole hour and the tenth of it about the
//!     burst, read at one overview bucket a column at least (`k1`) and at 64 (`k64`); and a
//!     million of them, read from one bucket a column (`million_k1`) and one by one
//!     (`million_exact`), which is also how 64 buckets a column reads so few;
//!   - `energy`: energy.tickwave's I, P and DIO0, whole;
//!   - `second`: a second of the bench crate's layout, V, I and DIO0, 100,000 samples each;
//!   - `overlaid`: the same second with V, I and P overlaid in one row, each on its own scale;
//!   - `decoded_*`: the bench crate's 4,000 SWD reads of DRW decoded as SWD, ADIv5 and MEM-AP:
//!     one read, its labels, parts and bits, and the whole recording, its tracks crowded. The
//!     decode runs to the recording's end in both.
//! - `svg`, `png`: the writers over the read's scene, its text and the decode's boxes, and the
//!   second's, its bands and lines; the PNG in day's colours.
use std::hint::black_box;
use std::num::NonZeroU32;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_bench::{CLOCK_HZ, Capture, SWD_BEFORE, SWD_PERIOD};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_render::{Ask, Colours, Scene, render};
use escapement_tickwave_view::{Cache, Oversample, Recording};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const DIR: &str = env!("CARGO_TARGET_TMPDIR");

static NEVER: AtomicBool = AtomicBool::new(false);

/// burst.tickwave's burst: from 30 minutes and a tick, 20,000,000 edges 2 ticks apart.
const BURST: i64 = 1_800_000_000_001;
const HOUR: i64 = 3_600_000_000_000;

/// A sidecar naming the recording `id` that decodes SWD on SWCLK and SWDIO, then ADIv5 and MEM-AP.
fn swd_stack(id: &str) -> String {
    format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n\n\
         [[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
         inputs = {{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }}\n\n\
         [[decode]]\nid = \"adi\"\ndecoder = \"adiv5\"\nversion = 1\n\
         inputs = {{ transfers = {{ analysis = \"swd\" }} }}\n\n\
         [[decode]]\nid = \"mem\"\ndecoder = \"mem-ap\"\nversion = 1\n\
         inputs = {{ accesses = {{ analysis = \"adi\" }} }}\n"
    )
}

/// SwdLong's 2,001st read of DRW, a bit either side: each takes 48 bits after the writes.
const READ: Range<i64> = 10 + (SWD_BEFORE + 2_000 * 48 - 1) * SWD_PERIOD
    ..10 + (SWD_BEFORE + 2_001 * 48 + 1) * SWD_PERIOD;

/// What a scene draws.
#[derive(Clone, Copy, Debug)]
enum Window {
    Short,
    BurstWhole(u32),
    BurstTenth(u32),
    BurstMillion(Oversample),
    Energy,
    Second,
    Overlaid,
    Read,
    Reads,
}

/// A file of the repository's, by its path from the root.
fn file(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

/// The recording at `path`, opened as the CLI opens one.
fn open(path: PathBuf) -> Arc<Recording> {
    let bytes = std::fs::read(path).unwrap();
    Arc::new(Recording::open(Arc::new(bytes), Cache::new(64 << 20)).unwrap())
}

/// SwdLong, with `swd_stack`'s sidecar.
fn decoded() -> Arc<Recording> {
    let bytes = std::fs::read(Capture::SwdLong.path(DIR)).unwrap();
    let rec = Recording::open(Arc::new(bytes), Cache::new(64 << 20)).unwrap();
    let sidecar = swd_stack(&rec.content_id().unwrap().to_string());
    Arc::new(rec.with_sidecar(&sidecar, &[]).unwrap())
}

/// The recording `w` reads, and the ask for it.
fn asked(w: Window) -> (Arc<Recording>, Ask) {
    let by = |k| Oversample::By(NonZeroU32::new(k).unwrap());
    let second = (4 * CLOCK_HZ) as i64..(5 * CLOCK_HZ) as i64;
    let (rec, window, names, oversample, decode): (_, Range<i64>, &[&str], _, _) = match w {
        Window::Short => {
            let rec = open(file("testdata/decoders/swd-wait-runs.tickwave"));
            let whole = 0..rec.length();
            (rec, whole, &["SWCLK", "SWDIO"], by(64), false)
        }
        Window::BurstWhole(k) => {
            let rec = open(file("web/fixtures/burst.tickwave"));
            (rec, 0..HOUR, &["D", "Q"], by(k), false)
        }
        Window::BurstTenth(k) => {
            let rec = open(file("web/fixtures/burst.tickwave"));
            let tenth = BURST - HOUR / 20..BURST + HOUR / 20;
            (rec, tenth, &["D", "Q"], by(k), false)
        }
        Window::BurstMillion(oversample) => {
            let rec = open(file("web/fixtures/burst.tickwave"));
            let million = BURST..BURST + 2_000_000;
            (rec, million, &["D", "Q"], oversample, false)
        }
        Window::Energy => {
            let rec = open(file("web/fixtures/energy.tickwave"));
            let whole = 0..rec.length();
            (rec, whole, &["I", "P", "DIO0"], by(64), false)
        }
        Window::Second => {
            let rec = open(Capture::Verge.path(DIR));
            (rec, second, &["V", "I", "DIO0"], by(64), false)
        }
        Window::Overlaid => {
            let rec = open(Capture::Overlaid.path(DIR));
            (rec, second, &["V", "I", "P", "DIO0"], by(64), false)
        }
        Window::Read => (decoded(), READ, &["SWCLK", "SWDIO"], by(64), true),
        Window::Reads => {
            let rec = decoded();
            let whole = 0..rec.length();
            (rec, whole, &["SWCLK", "SWDIO"], by(64), true)
        }
    };
    let channels = names.iter().map(|n| rec.channel(n).unwrap()).collect();
    let mut ask = Ask::new(window, channels).oversample(oversample);
    if decode {
        ask = ask.decoders(registry());
    }
    (rec, ask)
}

// The scene and the recording returned, so dropping them isn't counted.
#[library_benchmark]
#[bench::short(args = (Window::Short,), setup = asked)]
#[bench::wide_whole_k1(args = (Window::BurstWhole(1),), setup = asked)]
#[bench::wide_whole_k64(args = (Window::BurstWhole(64),), setup = asked)]
#[bench::wide_tenth_k1(args = (Window::BurstTenth(1),), setup = asked)]
#[bench::wide_tenth_k64(args = (Window::BurstTenth(64),), setup = asked)]
#[bench::wide_million_k1(args = (Window::BurstMillion(Oversample::By(NonZeroU32::MIN)),), setup = asked)]
#[bench::wide_million_exact(args = (Window::BurstMillion(Oversample::Exact),), setup = asked)]
#[bench::energy(args = (Window::Energy,), setup = asked)]
#[bench::second(args = (Window::Second,), setup = asked)]
#[bench::overlaid(args = (Window::Overlaid,), setup = asked)]
#[bench::decoded_read(args = (Window::Read,), setup = asked)]
#[bench::decoded_whole(args = (Window::Reads,), setup = asked)]
fn scene((rec, ask): (Arc<Recording>, Ask)) -> (Scene, Arc<Recording>) {
    let scene = render(&rec, &ask, &NEVER, &|_, _, _| {}).unwrap();
    black_box(scene.height());
    (scene, rec)
}

/// `w`'s scene, drawn.
fn drawn(w: Window) -> Scene {
    let (rec, ask) = asked(w);
    render(&rec, &ask, &NEVER, &|_, _, _| {}).unwrap()
}

#[library_benchmark]
#[bench::decoded_read(args = (Window::Read,), setup = drawn)]
#[bench::second(args = (Window::Second,), setup = drawn)]
fn svg(scene: Scene) -> (String, Scene) {
    let svg = scene.svg().unwrap();
    black_box(svg.len());
    (svg, scene)
}

#[library_benchmark]
#[bench::decoded_read(args = (Window::Read,), setup = drawn)]
#[bench::second(args = (Window::Second,), setup = drawn)]
fn png(scene: Scene) -> (Vec<u8>, Scene) {
    let png = scene.png(Colours::Day).unwrap();
    black_box(png.len());
    (png, scene)
}

library_benchmark_group!(name = render, benchmarks = [scene, svg, png]);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = render
);
