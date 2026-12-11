mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use escapement_tickwave_format::model::{
    ChannelData, RateOrigin, Ratio, Sample, Samples, SourceFormat,
};
use escapement_tickwave_import::saleae::{self, Error, SampleRate};

fn rate(hz: u64) -> SampleRate {
    SampleRate::new(hz).unwrap()
}

const DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../testdata/saleae/identify-swd"
);

fn names() -> Vec<(String, String)> {
    [
        ("digital_3_0", "SWCLK"),
        ("digital_3_1", "SWDIO"),
        ("digital_3_2", "NC"),
    ]
    .iter()
    .map(|(s, n)| (s.to_string(), n.to_string()))
    .collect()
}

struct Expect {
    initial: bool,
    count: usize,
    end: i64,
    first: &'static [i64],
    last: i64,
    sum: i64,
    xor: i64,
}

// Computed with numpy from the same files, round((t - begin) * rate), independently of the reader.
const EXPECT: [Expect; 3] = [
    Expect {
        initial: true,
        count: 15286,
        end: 523583070,
        first: &[376719436, 376720063, 376720710],
        last: 389758629,
        sum: 5868433063009,
        xor: 26084423,
    },
    Expect {
        initial: true,
        count: 1874,
        end: 523583100,
        first: &[376845415, 376846682, 376851176],
        last: 389756645,
        sum: 719527514550,
        xor: 7039266,
    },
    Expect {
        initial: false,
        count: 0,
        end: 523583030,
        first: &[],
        last: 0,
        sum: 0,
        xor: 0,
    },
];

#[test]
fn reads_identify_swd_as_numpy_does() {
    let rec = saleae::read(Path::new(DIR), &names(), None).unwrap();
    assert_eq!(rec.timebase, Ratio::integer(1_000_000_000).unwrap());
    assert_eq!(rec.length, 523583100);
    assert_eq!(rec.sources[0].begin_s, Some(0.07553184799994528));
    assert_eq!(rec.channels.len(), 3);
    for (channel, want) in rec.channels.into_iter().zip(&EXPECT) {
        let ChannelData::Digital(d) = channel.data else {
            panic!("{} is not digital", channel.name)
        };
        assert_eq!(d.initial, want.initial, "{}", channel.name);
        assert_eq!(d.end, want.end, "{}", channel.name);
        let edges: Vec<i64> = d.edges.collect();
        assert_eq!(edges.len(), want.count, "{}", channel.name);
        assert_eq!(&edges[..want.first.len()], want.first, "{}", channel.name);
        assert_eq!(
            edges.last().copied().unwrap_or(0),
            want.last,
            "{}",
            channel.name
        );
        assert_eq!(edges.iter().sum::<i64>(), want.sum, "{}", channel.name);
        assert_eq!(
            edges.iter().fold(0, |a, e| a ^ e),
            want.xor,
            "{}",
            channel.name
        );
    }
}

/// A copy of the identify-swd fixture in a fresh directory, with `edit` applied to one file.
fn broken(test: &str, file: &str, edit: impl FnOnce(&mut Vec<u8>)) -> PathBuf {
    broken_from(DIR, test, file, edit)
}

fn broken_from(src: &str, test: &str, file: &str, edit: impl FnOnce(&mut Vec<u8>)) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), dir.join(entry.file_name())).unwrap();
    }
    let path = dir.join(file);
    let mut bytes = fs::read(&path).unwrap();
    edit(&mut bytes);
    fs::write(&path, bytes).unwrap();
    dir
}

fn time_offset(index: usize) -> usize {
    60 + 8 * index
}

fn get_time(bytes: &[u8], index: usize) -> f64 {
    let at = time_offset(index);
    f64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn set_time(bytes: &mut [u8], index: usize, t: f64) {
    let at = time_offset(index);
    bytes[at..at + 8].copy_from_slice(&t.to_le_bytes());
}

#[test]
fn refuses_an_edge_off_the_grid() {
    let dir = broken("off_grid", "digital_3_0.bin", |b| {
        let t = get_time(b, 100);
        set_time(b, 100, t + 0.4e-9);
    });
    let err = saleae::read(&dir, &names(), None).unwrap_err();
    assert!(matches!(err, Error::OffGrid { index: 100, .. }), "{err}");
}

#[test]
fn accepts_an_edge_just_inside_the_tolerance() {
    let dir = broken("near_grid", "digital_3_0.bin", |b| {
        let t = get_time(b, 100);
        set_time(b, 100, t + 0.005e-9);
    });
    saleae::read(&dir, &names(), None).unwrap();
}

#[test]
fn refuses_edges_out_of_order() {
    let dir = broken("out_of_order", "digital_3_1.bin", |b| {
        let (a, c) = (get_time(b, 10), get_time(b, 11));
        set_time(b, 10, c);
        set_time(b, 11, a);
    });
    let err = saleae::read(&dir, &names(), None).unwrap_err();
    assert!(
        matches!(err, Error::NotIncreasing { index: 11, .. }),
        "{err}"
    );
}

#[test]
fn refuses_a_truncated_file() {
    let dir = broken("truncated", "digital_3_1.bin", |b| b.truncate(b.len() - 8));
    let err = saleae::read(&dir, &names(), None).unwrap_err();
    assert!(matches!(err, Error::Length { .. }), "{err}");
}

#[test]
fn refuses_channels_with_different_begins() {
    let dir = broken("begin", "digital_3_1.bin", |b| {
        let begin = f64::from_le_bytes(b[36..44].try_into().unwrap());
        b[36..44].copy_from_slice(&(begin + 1e-9).to_le_bytes());
    });
    let err = saleae::read(&dir, &names(), None).unwrap_err();
    assert!(
        matches!(
            err,
            Error::Mismatch {
                what: "begin time",
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn refuses_an_unknown_channel_type() {
    let dir = broken("kind", "digital_3_0.bin", |b| {
        b[12..16].copy_from_slice(&2i32.to_le_bytes())
    });
    let err = saleae::read(&dir, &names(), None).unwrap_err();
    assert!(matches!(err, Error::Unsupported { .. }), "{err}");
}

const SWD50: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../testdata/saleae/swd50-cut"
);

fn swd50_names() -> Vec<(String, String)> {
    [
        ("digital_4_0", "NRST"),
        ("analog_0", "SWCLK"),
        ("analog_1", "SWDIO"),
    ]
    .iter()
    .map(|(s, n)| (s.to_string(), n.to_string()))
    .collect()
}

// f64, because every f32 widens to f64 exactly, so equality still checks every bit.
struct ExpectAnalog {
    first: f64,
    at_2000: f64,
    last: f64,
    bit_sum: u64,
}

// Computed with numpy from the same files, independently of the reader.
const EXPECT_ANALOG: [ExpectAnalog; 2] = [
    ExpectAnalog {
        first: 3.2742061614990234,
        at_2000: 2.09637451171875,
        last: 3.3015975952148438,
        bit_sum: 54999831885490,
    },
    ExpectAnalog {
        first: 3.2841920852661133,
        at_2000: 2.8150784969329834,
        last: 3.2643353939056396,
        bit_sum: 53956932916676,
    },
];

#[test]
fn reads_analog_beside_digital_as_numpy_does() {
    let rec = saleae::read(Path::new(SWD50), &swd50_names(), None).unwrap();
    assert_eq!(rec.timebase, Ratio::integer(1_000_000_000).unwrap());
    // The digital channel runs to 11.03 ms; the analog cut stops at 50 us.
    assert_eq!(rec.length, 11031886);
    assert_eq!(rec.sources[0].begin_s, Some(-1.9995944403895518e-06));
    assert_eq!(rec.sources[0].trigger_s, Some(0.0));
    let mut channels = rec.channels.into_iter();
    let ChannelData::Digital(nrst) = channels.next().unwrap().data else {
        panic!("NRST is not digital")
    };
    assert!(nrst.initial);
    assert_eq!(nrst.end, 11031886);
    assert_eq!(nrst.edges.count(), 0);
    for (channel, want) in channels.zip(&EXPECT_ANALOG) {
        let ChannelData::Analog(a) = channel.data else {
            panic!("{} is not analog", channel.name)
        };
        assert_eq!(a.unit, "V");
        assert_eq!(a.first, 0, "{}", channel.name);
        assert_eq!(a.period, Ratio::ONE);
        assert_eq!(a.count, 50_000);
        let Samples::F32(samples) = a.samples else {
            panic!("f32 samples")
        };
        let v: Vec<f32> = samples.collect();
        assert_eq!(v.len(), 50_000);
        assert_eq!(f64::from(v[0]), want.first, "{}", channel.name);
        assert_eq!(f64::from(v[2000]), want.at_2000, "{}", channel.name);
        assert_eq!(f64::from(v[49_999]), want.last, "{}", channel.name);
        let sum: u64 = v.iter().map(|x| u64::from(x.to_bits())).sum();
        assert_eq!(sum, want.bit_sum, "{}", channel.name);
    }
}

#[test]
fn analog_alone_starts_at_its_own_begin() {
    let names = vec![("analog_1".to_string(), "SWDIO".to_string())];
    let rec = saleae::read(Path::new(SWD50), &names, None).unwrap();
    assert_eq!(rec.length, 50_000);
    assert_eq!(rec.sources[0].begin_s, Some(-1.999594440162178e-06));
}

/// An analog file whose begin sits off the digital channels' sample grid states its offset as
/// its phase, to the nearest thousandth of a sample (FORMAT.md, "Times"), and keeps its samples
/// there: the tick each lies in is the one before its place.
#[test]
fn an_analog_file_off_the_digital_grid_takes_the_offset_as_its_phase() {
    for (test, shift, first, phase) in [
        ("analog_phase_0_4", 0.4e-9, 0, Ratio::new(2, 5)),
        ("analog_phase_1_2374", 1.2374e-9, 1, Ratio::new(237, 1000)),
        // Within a thousandth of the grid: no phase.
        ("analog_phase_0", 0.0004e-9, 0, None),
    ] {
        let dir = broken_from(SWD50, test, "analog_0.bin", |b| {
            let begin = f64::from_le_bytes(b[24..32].try_into().unwrap());
            b[24..32].copy_from_slice(&(begin + shift).to_le_bytes());
        });
        let rec = saleae::read(&dir, &swd50_names(), None).unwrap();
        let ChannelData::Analog(a) = &rec.channels[1].data else {
            panic!("SWCLK is analog")
        };
        assert_eq!((a.first, a.phase), (first, phase), "{test}");
        // The digital channel ends past the analog ones, so the length stays its.
        assert_eq!(rec.length, 11031886, "{test}");
    }
    // Without the digital channel, tick 0 is SWDIO's begin, and SWCLK's last sample, at 49,999.4,
    // lasts into tick 50,000: the length covers it.
    let dir = broken_from(SWD50, "analog_phase_alone", "analog_0.bin", |b| {
        let begin = f64::from_le_bytes(b[24..32].try_into().unwrap());
        b[24..32].copy_from_slice(&(begin + 0.4e-9).to_le_bytes());
    });
    let names: Vec<(String, String)> = [("analog_1", "SWDIO"), ("analog_0", "SWCLK")]
        .iter()
        .map(|(s, n)| (s.to_string(), n.to_string()))
        .collect();
    let rec = saleae::read(&dir, &names, None).unwrap();
    assert_eq!(rec.length, 50_001);
}

/// A converted analog file off the digital grid keeps its phase and its samples' places: sample
/// `i` of a begin 0.4 samples on sits at `i + 2/5`, in the tick `i`.
#[test]
fn a_phased_analog_file_converts_with_its_places() {
    use escapement_tickwave_format::decode::Footer;
    use escapement_tickwave_format::header::ChannelKind;
    use escapement_tickwave_import::convert::{self, Pass, Progress, Settings, Step};
    struct Quiet;
    impl Progress for Quiet {
        fn start(&self, _: Pass<'_>, _: u64) -> Step {
            std::sync::Arc::new(|_| {})
        }
    }
    let dir = broken_from(SWD50, "analog_phase_convert", "analog_0.bin", |b| {
        let begin = f64::from_le_bytes(b[24..32].try_into().unwrap());
        b[24..32].copy_from_slice(&(begin + 0.4e-9).to_le_bytes());
    });
    let settings = Settings {
        level: 1,
        ..Settings::default()
    };
    let mut out = std::io::Cursor::new(Vec::new());
    convert::convert(
        &|| Ok(saleae::read(&dir, &swd50_names(), None)?),
        &settings,
        &Quiet,
        &mut out,
    )
    .unwrap();
    let file = out.into_inner();
    let footer = Footer::parse_file(&file).unwrap();
    let ChannelKind::Analog { phase, first, .. } = &footer.header.channels[1].data else {
        panic!("SWCLK is analog")
    };
    assert_eq!((*first, *phase), (0, Ratio::new(2, 5)));
    let grid = footer.grid(1).unwrap();
    assert_eq!(grid.d(), 5);
    for i in [0u64, 1, 49_999] {
        assert_eq!(
            footer.sample_place(1, i),
            Some(i128::from(5 * i + 2)),
            "sample {i}"
        );
        assert_eq!(footer.sample_axis_tick(1, i), Some(i as i64), "sample {i}");
    }
}

/// An analog file that begins before the digital channels, or at no time, is refused.
#[test]
fn refuses_analog_before_the_digital_channels_or_at_no_time() {
    let dir = broken_from(SWD50, "analog_before", "analog_0.bin", |b| {
        let begin = f64::from_le_bytes(b[24..32].try_into().unwrap());
        b[24..32].copy_from_slice(&(begin - 0.25e-9).to_le_bytes());
    });
    let err = saleae::read(&dir, &swd50_names(), None).unwrap_err();
    assert!(
        matches!(err, Error::AnalogBefore { samples, .. } if (samples - 0.25).abs() < 1e-3),
        "{err}"
    );
    for (test, begin, shown) in [
        ("analog_nan", f64::NAN, "NaN"),
        ("analog_inf", f64::INFINITY, "inf"),
    ] {
        let dir = broken_from(SWD50, test, "analog_0.bin", |b| {
            b[24..32].copy_from_slice(&begin.to_le_bytes());
        });
        let err = saleae::read(&dir, &swd50_names(), None).unwrap_err();
        assert!(matches!(err, Error::AnalogNoBegin { .. }), "{err}");
        let want = format!("its begin, {shown}, is no time");
        assert!(err.to_string().ends_with(&want), "{err}");
    }
}

/// An analog file that begins so far from the digital ones that its first sample's tick passes
/// what an i64 holds: refused, not added past i64::MAX.
#[test]
fn refuses_analog_beginning_past_what_a_tick_holds() {
    let dir = broken_from(SWD50, "analog_far", "analog_0.bin", |b| {
        b[24..32].copy_from_slice(&1e15f64.to_le_bytes());
    });
    let err = saleae::read(&dir, &swd50_names(), None).unwrap_err();
    assert!(
        matches!(&err, Error::Unsupported { what, .. } if what.starts_with("an analog file beginning")),
        "{err}"
    );
}

#[test]
fn refuses_a_downsampled_analog_file() {
    let dir = broken_from(SWD50, "downsample", "analog_1.bin", |b| {
        b[48..56].copy_from_slice(&2i64.to_le_bytes())
    });
    let err = saleae::read(&dir, &swd50_names(), None).unwrap_err();
    assert!(matches!(err, Error::Unsupported { .. }), "{err}");
}

#[test]
fn refuses_a_truncated_analog_file() {
    let dir = broken_from(SWD50, "analog_truncated", "analog_0.bin", |b| {
        b.truncate(b.len() - 4)
    });
    let err = saleae::read(&dir, &swd50_names(), None).unwrap_err();
    assert!(matches!(err, Error::Length { .. }), "{err}");
}

/// The whole of session50 (800 MB), a Saleae export outside the repository: `TICKWAVE_SESSION50`
/// names its folder, which holds `digital_4_0.bin`, `analog_0.bin` and `analog_1.bin`.
#[test]
#[ignore]
fn reads_session50() {
    let dir = common::outside("TICKWAVE_SESSION50");
    let names: Vec<_> = [
        ("digital_4_0", "NRST"),
        ("analog_0", "SWCLK"),
        ("analog_1", "SWDIO"),
    ]
    .iter()
    .map(|(s, n)| (s.to_string(), n.to_string()))
    .collect();
    let rec = saleae::read(&dir, &names, None).unwrap();
    for channel in rec.channels {
        match channel.data {
            ChannelData::Digital(d) => assert_eq!(d.edges.count(), 0),
            ChannelData::Analog(a) => {
                let Samples::F32(samples) = a.samples else {
                    panic!("f32 samples")
                };
                assert_eq!(a.first, 0);
                assert_eq!(samples.filter(|v| v.is_finite()).count(), 100_002_000);
            }
        }
    }
}

/// Rewrites a version 1 file as Logic 8, Logic Pro 8 and Logic Pro 16 write it, in version 0:
/// no chunk count, and no rate in a digital file or trigger in an analog one.
fn v1_to_v0(v1: &[u8]) -> Vec<u8> {
    let kind = i32::from_le_bytes(v1[12..16].try_into().unwrap());
    let mut v0 = v1[..8].to_vec();
    v0.extend(0i32.to_le_bytes());
    v0.extend(kind.to_le_bytes());
    match kind {
        // initial, begin, end, count, times
        0 => {
            v0.extend(&v1[24..28]);
            v0.extend(&v1[36..]);
        }
        // begin, rate as u64, downsample, count, samples
        1 => {
            v0.extend(&v1[24..32]);
            let rate = f64::from_le_bytes(v1[40..48].try_into().unwrap());
            v0.extend((rate as u64).to_le_bytes());
            v0.extend(&v1[48..]);
        }
        _ => panic!("type {kind}"),
    }
    v0
}

/// A version 0 copy of the export in `src`, in a fresh directory.
fn v0_copy(src: &str, test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let v1 = fs::read(entry.path()).unwrap();
        fs::write(dir.join(entry.file_name()), v1_to_v0(&v1)).unwrap();
    }
    dir
}

fn write_v0_digital(path: &Path, initial: u32, end: f64, times: &[f64]) {
    let mut b = b"<SALEAE>".to_vec();
    b.extend(0i32.to_le_bytes());
    b.extend(0i32.to_le_bytes());
    b.extend(initial.to_le_bytes());
    b.extend(0f64.to_le_bytes());
    b.extend(end.to_le_bytes());
    b.extend((times.len() as u64).to_le_bytes());
    for t in times {
        b.extend(t.to_le_bytes());
    }
    fs::write(path, b).unwrap();
}

/// What a recording holds, with its edges and samples read, to compare two.
#[derive(Debug, PartialEq)]
enum Read {
    Digital(bool, i64, Vec<i64>),
    Analog(i64, u64, Vec<u32>),
}

fn contents(rec: escapement_tickwave_format::model::Recording) -> (Ratio, i64, Vec<Read>) {
    let channels = rec
        .channels
        .into_iter()
        .map(|c| match c.data {
            ChannelData::Digital(d) => Read::Digital(d.initial, d.end, d.edges.collect()),
            ChannelData::Analog(a) => {
                let Samples::F32(s) = a.samples else {
                    panic!("f32 samples")
                };
                Read::Analog(a.first, a.count, s.map(f32::to_bits).collect())
            }
        })
        .collect();
    (rec.timebase, rec.length, channels)
}

fn rate_from(rec: &escapement_tickwave_format::model::Recording) -> Option<RateOrigin> {
    rec.sources[0].rate
}

#[test]
fn v0_infers_its_rate_and_reads_as_v1_does() {
    let dir = v0_copy(DIR, "v0_infer");
    let v0 = saleae::read(&dir, &names(), None).unwrap();
    assert_eq!(v0.sources[0].format, SourceFormat::SaleaeBinary0);
    assert_eq!(rate_from(&v0), Some(RateOrigin::Inferred));
    let v1 = saleae::read(Path::new(DIR), &names(), None).unwrap();
    assert_eq!(v1.sources[0].format, SourceFormat::SaleaeBinary1);
    assert_eq!(rate_from(&v1), None);
    assert_eq!(v0.sources[0].begin_s, v1.sources[0].begin_s);
    assert_eq!(contents(v0), contents(v1));
}

#[test]
fn v0_takes_a_given_rate() {
    let dir = v0_copy(DIR, "v0_given");
    let v0 = saleae::read(&dir, &names(), Some(rate(1_000_000_000))).unwrap();
    assert_eq!(rate_from(&v0), Some(RateOrigin::Given));
    let v1 = saleae::read(Path::new(DIR), &names(), None).unwrap();
    assert_eq!(contents(v0), contents(v1));
}

#[test]
fn v0_refuses_a_given_rate_its_edges_are_off() {
    let dir = v0_copy(DIR, "v0_given_low");
    let err = saleae::read(&dir, &names(), Some(rate(500_000_000))).unwrap_err();
    assert!(matches!(err, Error::OffGrid { .. }), "{err}");
}

#[test]
fn v0_infers_from_every_digital_file_in_the_export() {
    // digital_3_2 has no edges of its own; the rate comes from its neighbours'.
    let dir = v0_copy(DIR, "v0_pool");
    let names = vec![("digital_3_2".to_string(), "NC".to_string())];
    let rec = saleae::read(&dir, &names, None).unwrap();
    assert_eq!(rec.timebase, Ratio::integer(1_000_000_000).unwrap());
    assert_eq!(rate_from(&rec), Some(RateOrigin::Inferred));
}

#[test]
fn v0_inference_passes_over_files_that_are_no_channel() {
    let dir = v0_copy(DIR, "v0_strays");
    fs::write(dir.join("notes.bin"), b"not a capture").unwrap();
    fs::copy(
        Path::new(DIR).join("digital_3_0.bin"),
        dir.join("digital_9_9.bin"),
    )
    .unwrap();
    let rec = saleae::read(&dir, &names(), None).unwrap();
    assert_eq!(rec.timebase, Ratio::integer(1_000_000_000).unwrap());
}

#[test]
fn v0_infers_the_lowest_rate_its_edges_fit() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("v0_lowest");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let names = vec![("digital_0".to_string(), "A".to_string())];
    let at = |ticks: &[u64], rate: f64| ticks.iter().map(|&k| k as f64 / rate).collect::<Vec<_>>();
    for (ticks, rate, want) in [
        (&[3u64, 7, 10, 25, 1001][..], 50e6, 50_000_000),
        (&[2, 6, 10, 24, 1000], 50e6, 25_000_000),
        (&[1, 2, 4, 5, 3001], 1e9, 1_000_000_000),
    ] {
        write_v0_digital(&dir.join("digital_0.bin"), 0, 0.01, &at(ticks, rate));
        let rec = saleae::read(&dir, &names, None).unwrap();
        assert_eq!(
            rec.timebase,
            Ratio::integer(want).unwrap(),
            "{ticks:?} at {rate}"
        );
        let ChannelData::Digital(d) = rec.channels.into_iter().next().unwrap().data else {
            panic!("not digital")
        };
        let scale = want as f64 / rate;
        let edges: Vec<i64> = d.edges.collect();
        let expect: Vec<i64> = ticks.iter().map(|&k| (k as f64 * scale) as i64).collect();
        assert_eq!(edges, expect, "{ticks:?} at {rate}");
    }
}

#[test]
fn v0_refuses_to_infer_from_edges_no_divisor_of_1_ghz_fits() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("v0_no_grid");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // 3 MHz does not divide 1 GHz, and ticks that are no multiple of 3 fit no rate that does.
    let times: Vec<f64> = [1u64, 2, 4, 5, 3001]
        .iter()
        .map(|&k| k as f64 / 3e6)
        .collect();
    write_v0_digital(&dir.join("digital_0.bin"), 0, 0.01, &times);
    let names = vec![("digital_0".to_string(), "A".to_string())];
    let err = saleae::read(&dir, &names, None).unwrap_err();
    assert!(matches!(err, Error::NoRate(_)), "{err}");
    let rec = saleae::read(&dir, &names, Some(rate(3_000_000))).unwrap();
    assert_eq!(rec.timebase, Ratio::integer(3_000_000).unwrap());
}

#[test]
fn v0_with_no_edges_needs_a_rate() {
    let dir = v0_copy(SWD50, "v0_flat");
    let names = vec![("digital_4_0".to_string(), "NRST".to_string())];
    let err = saleae::read(&dir, &names, None).unwrap_err();
    assert!(matches!(err, Error::NoRate(_)), "{err}");
    let rec = saleae::read(&dir, &names, Some(rate(1_000_000_000))).unwrap();
    assert_eq!(rec.timebase, Ratio::integer(1_000_000_000).unwrap());
}

#[test]
fn v0_analog_gives_the_digital_channels_their_rate() {
    let dir = v0_copy(SWD50, "v0_analog");
    let v0 = saleae::read(&dir, &swd50_names(), None).unwrap();
    assert_eq!(rate_from(&v0), None);
    assert_eq!(v0.sources[0].trigger_s, None);
    let v1 = saleae::read(Path::new(SWD50), &swd50_names(), None).unwrap();
    assert_eq!(contents(v0), contents(v1));
}

#[test]
fn refuses_a_given_rate_a_file_contradicts() {
    let dir = v0_copy(SWD50, "v0_contradicted");
    let err = saleae::read(&dir, &swd50_names(), Some(rate(500_000_000))).unwrap_err();
    assert!(
        matches!(
            err,
            Error::RateDiffers { given, .. } if given.hz() == 500_000_000
        ),
        "{err}"
    );
}

#[test]
fn refuses_files_of_two_versions() {
    let dir = broken_from(SWD50, "mixed_versions", "analog_0.bin", |b| {
        *b = v1_to_v0(b);
    });
    let err = saleae::read(&dir, &swd50_names(), None).unwrap_err();
    assert!(
        matches!(
            err,
            Error::Mismatch {
                what: "export version",
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn refuses_a_truncated_v0_file() {
    let dir = v0_copy(DIR, "v0_truncated");
    let path = dir.join("digital_3_1.bin");
    let mut b = fs::read(&path).unwrap();
    b.truncate(b.len() - 8);
    fs::write(&path, b).unwrap();
    let err = saleae::read(&dir, &names(), None).unwrap_err();
    assert!(matches!(err, Error::Length { .. }), "{err}");
}

#[test]
fn names_a_channel_the_export_lacks() {
    let names = vec![("digital_7_7".to_string(), "X".to_string())];
    let err = saleae::read(Path::new(DIR), &names, None).unwrap_err();
    assert!(
        matches!(err, Error::NoFile(ref f) if f == "digital_7_7.bin"),
        "{err}"
    );
}

#[test]
fn parses_rates() {
    for (s, hz) in [
        ("50000000", 50_000_000),
        ("50M", 50_000_000),
        ("12.5M", 12_500_000),
        ("781.25k", 781_250),
        (" 2 k ", 2_000),
        ("1G", 1_000_000_000),
        ("1.000M", 1_000_000),
    ] {
        assert_eq!(s.parse::<SampleRate>().map(SampleRate::hz), Ok(hz), "{s:?}");
    }
    for s in [
        "",
        "M",
        "0",
        "1.5",
        "50m",
        "50 MHz",
        "-5",
        "1e6",
        "9007199254740992",
        ".5M",
    ] {
        assert!(s.parse::<SampleRate>().is_err(), "{s:?}");
    }
}

/// Version 0 exports captured at 50 MS/s, outside the repository: `TICKWAVE_SALEAE_V0` names a
/// folder holding `oscan5/ground`, of `digital_0.bin` to `digital_3.bin`, and `dio/coupling-1` and
/// `dio/loop-1`, each of `digital_4.bin` to `digital_7.bin`.
#[test]
#[ignore]
fn infers_50_mhz_for_version_0_exports() {
    let root = common::outside("TICKWAVE_SALEAE_V0");
    for (dir, channels) in [
        ("oscan5/ground", 0..4),
        ("dio/coupling-1", 4..8),
        ("dio/loop-1", 4..8),
    ] {
        let dir = root.join(dir);
        let names: Vec<_> = channels
            .map(|n| (format!("digital_{n}"), format!("D{n}")))
            .collect();
        let rec = saleae::read(&dir, &names, None).unwrap();
        assert_eq!(
            rec.timebase,
            Ratio::integer(50_000_000).unwrap(),
            "{}",
            dir.display()
        );
        let err = saleae::read(&dir, &names, Some(rate(25_000_000))).unwrap_err();
        assert!(
            matches!(err, Error::OffGrid { .. }),
            "{}: {err}",
            dir.display()
        );
    }
}

#[test]
fn an_edge_at_the_end_time_lies_outside_the_capture() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("edge_at_end");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let names = vec![("digital_0".to_string(), "A".to_string())];
    write_v0_digital(&dir.join("digital_0.bin"), 0, 1e-6, &[1e-8, 999e-9]);
    let rec = saleae::read(&dir, &names, Some(rate(1_000_000_000))).unwrap();
    assert_eq!(rec.length, 1000);
    write_v0_digital(&dir.join("digital_0.bin"), 0, 1e-6, &[1e-8, 1e-6]);
    let err = saleae::read(&dir, &names, Some(rate(1_000_000_000))).unwrap_err();
    assert!(
        matches!(
            err,
            Error::OutOfCapture {
                tick: 1000,
                end: 1000,
                ..
            }
        ),
        "{err}"
    );
}

/// An empty directory for one test's export.
fn fresh(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A version 1 digital file, as the Logic MSO writes it: an edge at each of `ticks` and its end at
/// `end`, all at `rate` from `begin`.
fn write_v1_digital(path: &Path, rate: f64, begin: f64, end: i64, ticks: &[i64]) {
    let mut b = b"<SALEAE>".to_vec();
    b.extend(1i32.to_le_bytes());
    b.extend(0i32.to_le_bytes());
    b.extend(1i64.to_le_bytes());
    b.extend(0u32.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend(begin.to_le_bytes());
    b.extend((begin + end as f64 / rate).to_le_bytes());
    b.extend((ticks.len() as i64).to_le_bytes());
    for &k in ticks {
        b.extend((begin + k as f64 / rate).to_le_bytes());
    }
    fs::write(path, b).unwrap();
}

/// A version 1 analog file: `samples` at `rate` from `begin`, triggered at 0.
fn write_v1_analog(path: &Path, rate: f64, begin: f64, samples: &[f32]) {
    let mut b = b"<SALEAE>".to_vec();
    b.extend(1i32.to_le_bytes());
    b.extend(1i32.to_le_bytes());
    b.extend(1i64.to_le_bytes());
    b.extend(begin.to_le_bytes());
    b.extend(0f64.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend(1u64.to_le_bytes());
    b.extend((samples.len() as u64).to_le_bytes());
    for s in samples {
        b.extend(s.to_le_bytes());
    }
    fs::write(path, b).unwrap();
}

/// Rewrites every file in `dir` as version 0.
fn to_v0(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let v1 = fs::read(&path).unwrap();
        fs::write(&path, v1_to_v0(&v1)).unwrap();
    }
}

fn named(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(s, n)| (s.to_string(), n.to_string()))
        .collect()
}

/// The Logic MSO export that was refused: two analog files at 25 MS/s, beginning 16 ns after a
/// digital file timestamped at 1 GHz begins. The digital file's edges are 1 GHz ticks, and its end
/// 20 us on; each analog file holds 600 samples, 24 us, so the analog channels end last.
const MSO_BEGIN: f64 = -0.007;
const MSO_ANALOG_BEGIN: f64 = -0.006999984;
const MSO_EDGES: [i64; 5] = [100, 517, 4_000, 4_001, 19_999];
const MSO_END: i64 = 20_000;

fn mso_samples(channel: u8) -> Vec<f32> {
    (0..600u16)
        .map(|i| f32::from(i) * 0.25 - f32::from(channel))
        .collect()
}

/// Writes the MSO export's digital file, its analog files, or both, into a fresh directory.
fn mso(test: &str, digital: bool, analog: bool) -> PathBuf {
    let dir = fresh(test);
    if digital {
        write_v1_digital(
            &dir.join("digital_3_0.bin"),
            1e9,
            MSO_BEGIN,
            MSO_END,
            &MSO_EDGES,
        );
    }
    if analog {
        for c in 0..2 {
            write_v1_analog(
                &dir.join(format!("analog_{c}.bin")),
                25e6,
                MSO_ANALOG_BEGIN,
                &mso_samples(c),
            );
        }
    }
    dir
}

fn mso_names() -> Vec<(String, String)> {
    named(&[("digital_3_0", "D"), ("analog_0", "A0"), ("analog_1", "A1")])
}

struct Quiet;

impl escapement_tickwave_import::convert::Progress for Quiet {
    fn start(
        &self,
        _: escapement_tickwave_import::convert::Pass<'_>,
        _: u64,
    ) -> escapement_tickwave_import::convert::Step {
        std::sync::Arc::new(|_| {})
    }
}

/// The .tickwave the export in `dir` converts to.
fn converted(dir: &Path, names: &[(String, String)]) -> Vec<u8> {
    use escapement_tickwave_import::convert::{self, Settings};
    let mut out = std::io::Cursor::new(Vec::new());
    convert::convert(
        &|| Ok(saleae::read(dir, names, None)?),
        &Settings::default(),
        &Quiet,
        &mut out,
    )
    .unwrap();
    out.into_inner()
}

/// A recording's rate, its length, and each channel's items on its axis, by name: its edges, or
/// its samples' ticks and values.
type Places = (Ratio, i64, BTreeMap<String, (Vec<i64>, Vec<(i64, Sample)>)>);

fn places(file: &[u8]) -> Places {
    use escapement_tickwave_format::decode::{BlockChannel, Index};
    let index = Index::of_file(file).unwrap();
    let head = &index.footer;
    let mut by_name = BTreeMap::new();
    for (c, channel) in head.header.channels.iter().enumerate() {
        let (mut edges, mut samples) = (Vec::new(), Vec::new());
        for block in index.channel_blocks(file, c).unwrap() {
            match block.data {
                BlockChannel::Digital { edges: e, .. } => edges.extend(e),
                BlockChannel::Analog {
                    first_index,
                    values,
                } => {
                    samples.extend(values.iter().enumerate().map(|(k, v)| {
                        (head.sample_axis_tick(c, first_index + k as u64).unwrap(), v)
                    }))
                }
            }
        }
        by_name.insert(channel.name.clone(), (edges, samples));
    }
    (head.header.timebase, head.header.length, by_name)
}

/// The Logic MSO export converts in one go: 1 GHz ticks, the analog samples 40 ticks apart from
/// tick 16, and every edge and sample where the export put it.
#[test]
fn an_export_whose_files_record_two_rates_converts_at_the_fastest() {
    let dir = mso("mso_one_go", true, true);
    let rec = saleae::read(&dir, &mso_names(), None).unwrap();
    assert_eq!(rec.timebase, Ratio::integer(1_000_000_000).unwrap());
    assert_eq!(rate_from(&rec), None, "a file records the rate");
    assert_eq!(rec.sources[0].begin_s, Some(MSO_BEGIN));
    // The analog channels' last sample, 599, lasts 40 ticks from 16 + 599 * 40.
    assert_eq!(rec.length, 16 + 600 * 40);
    for (c, channel) in rec.channels.into_iter().enumerate() {
        match channel.data {
            ChannelData::Digital(d) => {
                assert_eq!(c, 0);
                assert_eq!(d.end, MSO_END);
                assert_eq!(d.edges.collect::<Vec<_>>(), MSO_EDGES);
            }
            ChannelData::Analog(a) => {
                assert_eq!(
                    (a.first, a.phase, a.period),
                    (16, None, Ratio::integer(40).unwrap()),
                    "{}",
                    channel.name
                );
                let Samples::F32(s) = a.samples else {
                    panic!("f32 samples")
                };
                assert_eq!(s.collect::<Vec<_>>(), mso_samples(c as u8 - 1));
            }
        }
    }
    let file = converted(&dir, &mso_names());
    let (timebase, length, items) = places(&file);
    assert_eq!((timebase.num(), length), (1_000_000_000, 24_016));
    assert_eq!(items["D"].0, MSO_EDGES);
    for (name, c) in [("A0", 0), ("A1", 1)] {
        let ticks: Vec<i64> = items[name].1.iter().map(|&(t, _)| t).collect();
        let want: Vec<i64> = (0..600).map(|i| 16 + 40 * i).collect();
        assert_eq!(ticks, want, "{name}");
        let values: Vec<Sample> = mso_samples(c).into_iter().map(Into::into).collect();
        let got: Vec<_> = items[name].1.iter().map(|&(_, v)| v).collect();
        assert_eq!(got, values, "{name}");
    }
}

/// The route around the refusal, the digital and analog files converted apart and merged with the
/// analog one moved 16 ns, gives the same channels with every item at the same place.
#[test]
fn an_export_of_two_rates_puts_its_items_where_converting_apart_and_merging_does() {
    use escapement_tickwave_import::merge::{self, Input, InputSettings, Settings};
    let whole = converted(&mso("mso_whole", true, true), &mso_names());
    let digital = converted(
        &mso("mso_digital", true, false),
        &named(&[("digital_3_0", "D")]),
    );
    let analog = converted(
        &mso("mso_analog", false, true),
        &named(&[("analog_0", "A0"), ("analog_1", "A1")]),
    );
    let open = || -> Result<Vec<Input>, merge::Error> {
        Ok(vec![
            Input::read(std::sync::Arc::new(digital.clone()), "d")?,
            Input::read(std::sync::Arc::new(analog.clone()), "a")?,
        ])
    };
    let settings = Settings {
        inputs: vec![
            InputSettings::default(),
            InputSettings {
                align: Some("16ns".into()),
                ..InputSettings::default()
            },
        ],
        ..Settings::default()
    };
    let mut out = std::io::Cursor::new(Vec::new());
    merge::merge(&open, &settings, &Quiet, &mut out).unwrap();
    let merged = places(&out.into_inner());
    let one_go = places(&whole);
    assert_eq!(one_go.0, merged.0, "the rate");
    assert_eq!(one_go.1, merged.1, "the length");
    assert_eq!(
        one_go.2.keys().collect::<Vec<_>>(),
        merged.2.keys().collect::<Vec<_>>()
    );
    for (name, (edges, samples)) in &one_go.2 {
        let (merged_edges, merged_samples) = &merged.2[name];
        assert_eq!(edges, merged_edges, "{name}");
        assert_eq!(samples.len(), merged_samples.len(), "{name}");
        if let Some(i) = (0..samples.len()).find(|&i| samples[i] != merged_samples[i]) {
            panic!(
                "{name}: sample {i}, as (tick, value), is {:?} in one go and {:?} merged",
                samples[i], merged_samples[i]
            );
        }
    }
}

/// An analog rate faster than the digital one sets the tick rate, and the digital file's edges,
/// at a rate that divides it, sit on its grid.
#[test]
fn an_analog_rate_faster_than_the_digital_one_sets_the_tick_rate() {
    let dir = fresh("analog_faster");
    write_v1_digital(
        &dir.join("digital_0.bin"),
        50e6,
        0.0,
        1_000,
        &[3, 10, 25, 999],
    );
    write_v1_analog(&dir.join("analog_0.bin"), 200e6, 0.0, &[0.5; 4_000]);
    // 40 MS/s, 5 ticks of 200 MHz apart, from 15 ns: tick 3.
    write_v1_analog(&dir.join("analog_1.bin"), 40e6, 15e-9, &[1.5; 10]);
    let names = named(&[("digital_0", "D"), ("analog_0", "A"), ("analog_1", "B")]);
    let rec = saleae::read(&dir, &names, None).unwrap();
    assert_eq!(rec.timebase, Ratio::integer(200_000_000).unwrap());
    assert_eq!(rec.length, 4_000);
    let mut channels = rec.channels.into_iter();
    let ChannelData::Digital(d) = channels.next().unwrap().data else {
        panic!("D is digital")
    };
    assert_eq!(d.end, 4_000);
    assert_eq!(d.edges.collect::<Vec<_>>(), [12, 40, 100, 3_996]);
    let periods: Vec<_> = channels
        .map(|c| match c.data {
            ChannelData::Analog(a) => (a.first, a.phase, a.period.num()),
            ChannelData::Digital(_) => panic!("{} is analog", c.name),
        })
        .collect();
    assert_eq!(periods, [(0, None, 1), (3, None, 5)]);
    // From 15.5 ns, tick 3.1: a phase beside the period, and each sample in the tick its place
    // 3.1 + 5i falls in.
    write_v1_analog(&dir.join("analog_1.bin"), 40e6, 15.5e-9, &[1.5; 10]);
    let rec = saleae::read(&dir, &names, None).unwrap();
    let ChannelData::Analog(b) = &rec.channels[2].data else {
        panic!("B is analog")
    };
    assert_eq!(
        (b.first, b.phase, b.period.num()),
        (3, Ratio::new(1, 10), 5)
    );
    let (_, _, items) = places(&converted(&dir, &names));
    let ticks: Vec<i64> = items["B"].1.iter().map(|&(t, _)| t).collect();
    assert_eq!(ticks, (0..10).map(|i| 3 + 5 * i).collect::<Vec<_>>());
}

/// Two rates, the faster no multiple of the slower, are refused, naming both files, whichever is
/// named first.
#[test]
fn refuses_two_rates_that_do_not_divide_naming_both_files() {
    let dir = fresh("rates_apart");
    write_v1_digital(
        &dir.join("digital_3_0.bin"),
        1e9,
        MSO_BEGIN,
        MSO_END,
        &MSO_EDGES,
    );
    write_v1_analog(&dir.join("analog_0.bin"), 3e6, MSO_BEGIN, &[0.0; 10]);
    for names in [
        named(&[("digital_3_0", "D"), ("analog_0", "A")]),
        named(&[("analog_0", "A"), ("digital_3_0", "D")]),
    ] {
        let err = saleae::read(&dir, &names, None).unwrap_err();
        let Error::RatesApart {
            path,
            rate,
            fastest,
            fastest_rate,
        } = &err
        else {
            panic!("{err}")
        };
        assert_eq!(path.file_name().unwrap(), "analog_0.bin", "{err}");
        assert_eq!(fastest.file_name().unwrap(), "digital_3_0.bin", "{err}");
        assert_eq!((rate.hz(), fastest_rate.hz()), (3_000_000, 1_000_000_000));
        assert!(
            err.to_string().ends_with("`tickwave merge --align`"),
            "{err}"
        );
    }
}

/// A version 0 export's digital files record no rate. Beside an analog file, the rate inferred is
/// the lowest the analog rate divides and the edges fit, whatever lower rate the edges alone fit.
#[test]
fn v0_beside_analog_infers_the_lowest_rate_the_analog_rate_divides_and_the_edges_fit() {
    let names = named(&[("digital_0", "D"), ("analog_0", "A")]);
    // Edges as 1 GHz ticks, the analog file at 25 MS/s from 40 ns.
    for (test, edges, want, origin) in [
        // On 40 ns, the analog file's own grid: its rate.
        ("v0_mixed_40", &[40i64, 80, 120, 280][..], 25_000_000, None),
        // On 100 ns, which 10 MHz fits but 25 MHz doesn't: 50 MHz.
        (
            "v0_mixed_100",
            &[100, 200, 300, 700],
            50_000_000,
            Some(RateOrigin::Inferred),
        ),
        // On 8 ns: 125 MHz.
        (
            "v0_mixed_8",
            &[8, 16, 24, 56],
            125_000_000,
            Some(RateOrigin::Inferred),
        ),
    ] {
        let dir = fresh(test);
        write_v1_digital(&dir.join("digital_0.bin"), 1e9, 0.0, 10_000, edges);
        write_v1_analog(&dir.join("analog_0.bin"), 25e6, 40e-9, &[0.5; 100]);
        to_v0(&dir);
        let rec = saleae::read(&dir, &names, None).unwrap();
        assert_eq!(rec.timebase, Ratio::integer(want).unwrap(), "{test}");
        assert_eq!(rate_from(&rec), origin, "{test}");
        let scale = 1_000_000_000 / want as i64;
        let mut channels = rec.channels.into_iter();
        let ChannelData::Digital(d) = channels.next().unwrap().data else {
            panic!("D is digital")
        };
        let expect: Vec<i64> = edges.iter().map(|k| k / scale).collect();
        assert_eq!(d.edges.collect::<Vec<_>>(), expect, "{test}");
        let ChannelData::Analog(a) = channels.next().unwrap().data else {
            panic!("A is analog")
        };
        let period = want / 25_000_000;
        assert_eq!(
            (a.first, a.period.num()),
            (period as i64, period),
            "{test}: 40 ns is one sample"
        );
    }
}

/// A rate given must be one every rate the files record divides: the file whose rate doesn't is
/// named. One that every rate divides is the tick rate.
#[test]
fn a_given_rate_is_one_every_recorded_rate_divides() {
    let dir = mso("mso_given", true, true);
    let err = saleae::read(&dir, &mso_names(), Some(rate(1_500_000_000))).unwrap_err();
    assert!(
        matches!(&err, Error::RateDiffers { path, recorded, .. }
            if path.file_name().unwrap() == "digital_3_0.bin" && recorded.hz() == 1_000_000_000),
        "{err}"
    );
    let rec = saleae::read(&dir, &mso_names(), Some(rate(2_000_000_000))).unwrap();
    assert_eq!(rec.timebase, Ratio::integer(2_000_000_000).unwrap());
    assert_eq!(rate_from(&rec), Some(RateOrigin::Given));
    assert_eq!(rec.length, 2 * 24_016);
    let ChannelData::Analog(a) = &rec.channels[1].data else {
        panic!("A0 is analog")
    };
    assert_eq!((a.first, a.phase, a.period.num()), (32, None, 80));
    // A given rate settles two recorded rates that don't divide each other, where both divide it;
    // one that only the faster divides names the slower's file.
    let dir = fresh("given_apart");
    write_v1_digital(
        &dir.join("digital_3_0.bin"),
        1e9,
        MSO_BEGIN,
        MSO_END,
        &MSO_EDGES,
    );
    write_v1_analog(&dir.join("analog_0.bin"), 3e6, MSO_BEGIN, &[0.0; 10]);
    let names = named(&[("digital_3_0", "D"), ("analog_0", "A")]);
    let rec = saleae::read(&dir, &names, Some(rate(3_000_000_000))).unwrap();
    assert_eq!(rec.timebase, Ratio::integer(3_000_000_000).unwrap());
    let err = saleae::read(&dir, &names, Some(rate(2_000_000_000))).unwrap_err();
    assert!(
        matches!(&err, Error::RateDiffers { path, .. }
            if path.file_name().unwrap() == "analog_0.bin"),
        "{err}"
    );
}

/// The export version is held to the first file named, the begin time to the first digital file:
/// each mismatch names the file it is held to beside the one that differs.
#[test]
fn a_mismatch_names_the_file_it_differs_from() {
    let dir = mso("mismatch_version", true, true);
    let path = dir.join("digital_3_0.bin");
    let v1 = fs::read(&path).unwrap();
    fs::write(&path, v1_to_v0(&v1)).unwrap();
    let names = named(&[("analog_0", "A0"), ("digital_3_0", "D")]);
    let err = saleae::read(&dir, &names, None).unwrap_err();
    assert!(
        matches!(&err, Error::Mismatch { path, first, what: "export version" }
            if path.file_name().unwrap() == "digital_3_0.bin"
                && first.file_name().unwrap() == "analog_0.bin"),
        "{err}"
    );
    let dir = mso("mismatch_begin", true, true);
    write_v1_digital(
        &dir.join("digital_3_1.bin"),
        1e9,
        MSO_BEGIN + 1e-9,
        MSO_END,
        &[],
    );
    let names = named(&[
        ("analog_0", "A0"),
        ("digital_3_0", "D"),
        ("digital_3_1", "E"),
    ]);
    let err = saleae::read(&dir, &names, None).unwrap_err();
    assert!(
        matches!(&err, Error::Mismatch { path, first, what: "begin time" }
            if path.file_name().unwrap() == "digital_3_1.bin"
                && first.file_name().unwrap() == "digital_3_0.bin"),
        "{err}"
    );
}
