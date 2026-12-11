//! Reading zips as tickwave's readers do: every file of the largest fixture zip unzipped, the
//! largest fixture sigrok `.sr` (a zip) read, and a few-MiB `.sr` written here read and its
//! channels drained, as instructions and estimated cycles under Callgrind.
use std::hint::black_box;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use escapement_tickwave_format::model::{ChannelData, Samples};
use escapement_tickwave_import::input::Input;
use escapement_tickwave_import::sigrok;
use escapement_tickwave_import::sigrok::Import;
use escapement_tickwave_import::zipped::{Data, Limits, Zipped};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

fn read(path: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

// Its directory read, a stored file read in place, a deflated one inflated.
#[library_benchmark]
#[bench::set(args = ("web/fixtures/zip/set.zip",), setup = read)]
fn unzip(bytes: Vec<u8>) {
    let input: Arc<dyn Input> = Arc::new(bytes);
    let mut zipped = Zipped::open(Arc::clone(&input), &|_| true, Limits::default()).unwrap();
    let mut n = 0;
    for entry in zipped.entries().to_vec() {
        match entry.data {
            Data::Stored { start } => {
                let mut bytes = vec![0; entry.size as usize];
                input.read_at(start, &mut bytes);
                n += bytes.len();
            }
            Data::Deflated => zipped
                .inflate(&entry, &mut |chunk| n += chunk.len())
                .unwrap(),
        }
    }
    black_box(n);
}

#[library_benchmark]
#[bench::markers(args = ("testdata/import/markers-1000.sr",), setup = read)]
fn sr(bytes: Vec<u8>) {
    black_box(sigrok::read_bytes(bytes, "markers-1000.sr").unwrap());
}

/// A session file as libsigrok's srzip output writes one, deflated: six probes a byte, 4 Mi
/// samples in four 1 MiB `logic-1-N` chunks, and two analog channels of 512 Ki f32 samples each.
/// A clock toggles every 3 samples, a data line every 37 on average, the rest seldom; the analog
/// values are a slow wave with noise. Written to `CARGO_TARGET_TMPDIR` once.
fn large_sr(_: ()) -> Vec<u8> {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("large.sr");
    if let Ok(bytes) = std::fs::read(&path) {
        return bytes;
    }
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let member = |zip: &mut zip::ZipWriter<_>, name: &str, bytes: &[u8]| {
        zip.start_file(name, options).unwrap();
        zip.write_all(bytes).unwrap();
    };
    member(&mut zip, "version", b"2");
    let meta = "[global]\nsigrok version=0.5.2\n\n[device 1]\ncapturefile=logic-1\n\
                total probes=6\nsamplerate=1 MHz\ntotal analog=2\nprobe1=CLK\nprobe2=DATA\n\
                probe3=CS\nprobe4=IRQ\nprobe5=A\nprobe6=B\nanalog7=V\nanalog8=mA\nunitsize=1\n";
    member(&mut zip, "metadata", meta.as_bytes());
    let (mut data, mut cs, mut slow) = (0u8, 0u8, 0u8);
    for chunk in 1..=4 {
        let mut bytes = Vec::with_capacity(1 << 20);
        for i in 0..1u64 << 20 {
            let r = next();
            if r % 37 == 0 {
                data ^= 1;
            }
            if r % 4099 == 0 {
                cs ^= 1;
            }
            if r % 65_537 == 0 {
                slow ^= 0b1100;
            }
            let clock = ((i / 3) & 1) as u8;
            bytes.push(clock | data << 1 | cs << 2 | slow << 2);
        }
        member(&mut zip, &format!("logic-1-{chunk}"), &bytes);
    }
    for (n, scale) in [(7, 3.3f32), (8, 120.0)] {
        let values: Vec<u8> = (0..1u32 << 19)
            .flat_map(|i| {
                let wave = (i as f32 / 4096.0).sin() * scale;
                let noise = (next() % 1000) as f32 / 1000.0 * scale / 50.0;
                (wave + noise).to_le_bytes()
            })
            .collect();
        member(&mut zip, &format!("analog-1-{n}-1"), &values);
    }
    let bytes = zip.finish().unwrap().into_inner();
    let partial = path.with_extension("partial");
    std::fs::write(&partial, &bytes).unwrap();
    std::fs::rename(&partial, &path).unwrap();
    bytes
}

/// Every item of every channel, as a conversion takes them.
fn drain(import: Import) -> u64 {
    let mut n = 0;
    for channel in import.recording.channels {
        match channel.data {
            ChannelData::Digital(d) => n += d.edges.count() as u64,
            ChannelData::Analog(a) => {
                if let Samples::F32(values) = a.samples {
                    n += values.count() as u64;
                }
            }
        }
    }
    n
}

// The session file read: every member inflated once to check it.
#[library_benchmark]
#[bench::large(args = ((),), setup = large_sr)]
fn sr_read(bytes: Vec<u8>) {
    black_box(sigrok::read_bytes(bytes, "large.sr").unwrap());
}

// Read, then every channel drained: each channel's members inflated again.
#[library_benchmark]
#[bench::large(args = ((),), setup = large_sr)]
fn sr_drain(bytes: Vec<u8>) {
    black_box(drain(sigrok::read_bytes(bytes, "large.sr").unwrap()));
}

library_benchmark_group!(name = zips, benchmarks = [unzip, sr, sr_read, sr_drain]);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = zips
);
