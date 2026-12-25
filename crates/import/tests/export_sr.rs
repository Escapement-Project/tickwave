//! Recordings written as sigrok session files, read back by this crate's reader of them. Each
//! sample is held against what the recording has at its time.

mod common;

use std::io::{self, Read, Write};
use std::ops::{ControlFlow, Range};

use common::whole::{
    Events, Held, MHZ_100, Whole, channel, live, lossy, made, recordings, steps, tangled, trace,
    wire,
};
use escapement_tickwave_format::header::{Exact, IntCoding};
use escapement_tickwave_format::model::{Analog, ChannelData, Ratio, Sample, Samples};
use escapement_tickwave_import::convert::Settings;
use escapement_tickwave_import::derive::{Derive, Rule};
use escapement_tickwave_import::export_sr::{self, Error, Written};
use escapement_tickwave_import::saleae::SampleRate;
use escapement_tickwave_import::sigrok;

fn hz(rate: u64) -> SampleRate {
    SampleRate::new(rate).unwrap()
}

fn export(
    file: &Vec<u8>,
    channels: &[&str],
    window: Option<Range<i64>>,
    rate: Option<u64>,
) -> Result<(Vec<u8>, Written), Error> {
    let channels: Vec<String> = channels.iter().map(|&c| c.into()).collect();
    let mut out = Vec::new();
    let mut go_on = |_, _| ControlFlow::Continue(());
    let rate = rate.map(hz);
    let written = export_sr::write(file, &channels, window, rate, &mut out, &mut go_on)?;
    Ok((out, written))
}

/// What a session file holds of a channel in each sample.
enum Column {
    Logic(Vec<bool>),
    Analog(Vec<f32>),
}

/// A session file's channels by name, each with every sample, and its rate.
fn read(file: Vec<u8>) -> (u64, Vec<(String, Column)>) {
    let read = sigrok::read_bytes(file, "out.sr").unwrap();
    assert_eq!(read.skipped, []);
    let r = read.recording;
    let columns = (r.channels.into_iter())
        .map(|c| match c.data {
            ChannelData::Digital(d) => {
                let (mut level, mut levels) = (d.initial, Vec::new());
                for edge in d.edges.chain([d.end]) {
                    levels.resize(edge as usize, level);
                    level = !level;
                }
                (c.name, Column::Logic(levels))
            }
            ChannelData::Analog(a) => {
                let Samples::F32(values) = a.samples else {
                    panic!("a session's samples are f32")
                };
                (c.name, Column::Analog(values.collect()))
            }
        })
        .collect();
    (r.timebase.num(), columns)
}

/// What a session file can hold of `known`, a channel's steps over `window`: a logic channel's level
/// goes on where it isn't known, or is the one after where there is none before.
fn told(known: &Events, events: &Events, analog: bool, window: &Range<i64>) -> Events {
    if analog {
        return known.clone();
    }
    let level = |held: &Held| *held != Held::Unknown;
    // The one after, though the window may end before it.
    let after = (events.iter()).find(|(t, held)| *t > window.start && level(held));
    let first = after.map_or(Held::Level(false), |(_, held)| *held);
    let known = known.iter().copied().filter(|(_, held)| level(held));
    let all = [(window.start, first)].into_iter().chain(known);
    steps(all, window.clone())
}

/// Holds the session file of `whole`'s `window` against it. How many changes that has.
fn reads_back(name: &str, whole: &Whole, window: Range<i64>, rate: Option<u64>) -> usize {
    let name = format!("{name} {window:?} {rate:?}");
    let (file, written) = export(&whole.file, &[], Some(window.clone()), rate).unwrap();
    let (at, columns) = read(file);
    assert_eq!(at, written.rate.hz(), "{name}");
    assert_eq!(columns.len(), whole.channels.len(), "{name}");
    // `k` samples and `t` ticks from the start are `k × tick` and `t × sample` of one unit.
    let tick = u128::from(whole.timebase.num());
    let sample = u128::from(at) * u128::from(whole.timebase.den());
    let since = |t: i64| (t - window.start) as u128;
    assert_eq!(
        u128::from(written.samples),
        (since(window.end) * sample).div_ceil(tick),
        "{name}"
    );

    let (mut late, mut pulses, mut values, mut unknown, mut changes) = (false, 0, 0, 0, 0);
    let mut placed = Vec::new();
    for (channel, analog, events) in &whole.channels {
        let (_, column) = columns.iter().find(|(c, _)| c == channel).unwrap();
        let name = format!("{name} {channel}");
        let known = steps(events.iter().copied(), window.clone());
        unknown += known.iter().filter(|(_, h)| *h == Held::Unknown).count() as u64;
        let held = told(&known, events, *analog, &window);
        // The steps that a sample falls on: in turn, the last at or before each sample's time.
        let (mut now, mut shown) = (0, vec![false; held.len()]);
        for k in 0..written.samples {
            while (held.get(now + 1)).is_some_and(|s| since(s.0) * sample <= u128::from(k) * tick) {
                now += 1;
            }
            shown[now] = true;
            let same = match (column, held[now].1) {
                (Column::Logic(l), Held::Level(level)) => l[k as usize] == level,
                (Column::Analog(a), Held::Unknown) => a[k as usize].is_nan(),
                (Column::Analog(a), Held::Real(v)) => a[k as usize] == single(v),
                _ => false,
            };
            assert!(same, "{name}: {:?} at sample {k}", held[now]);
        }
        changes += held.len() - 1;
        let real = |held: &Held| *held != Held::Unknown;
        late |= (held.iter()).any(|(t, h)| real(h) && since(*t) * sample % tick != 0);
        if *analog {
            values += (held.iter().zip(&shown))
                .filter(|((_, h), s)| real(h) && !**s)
                .count();
            let inside = |t: &&(i64, Held)| window.contains(&t.0) && real(&t.1);
            placed.extend(events.iter().filter(inside).map(|t| t.0));
        } else {
            let Column::Logic(levels) = column else {
                panic!("{name}")
            };
            let edges = levels.windows(2).filter(|l| l[0] != l[1]).count();
            pulses += (held.len() - 1 - edges).div_ceil(2);
            placed.extend(held[1..].iter().map(|s| s.0));
        }
    }
    assert_eq!(
        (written.late, written.pulses, written.values),
        (late, pulses as u64, values as u64),
        "{name}"
    );
    assert_eq!((written.unknown, written.rounded), (unknown, 0), "{name}");

    if rate.is_none() {
        // A sample at each edge and at each analog sample, and at no lower rate: every rate that
        // has them all is a multiple of the lowest.
        let every = |rate: u64| {
            let sample = u128::from(rate) * u128::from(whole.timebase.den());
            placed
                .iter()
                .all(|&t| (since(t) * sample).is_multiple_of(tick))
        };
        assert!(every(at), "{name}: {at} Hz");
        for prime in (2..=at)
            .filter(|p| at.is_multiple_of(*p))
            .take_while(|p| *p < 100)
        {
            assert!(
                !every(at / prime),
                "{name}: {at} Hz, and {} would do",
                at / prime
            );
        }
    }
    changes
}

/// The nearest f32.
fn single(value: Sample) -> f32 {
    match value {
        Sample::F32(v) => v,
        Sample::F64(v) => v as f32,
        Sample::U64(v) => v as f32,
        Sample::I64(v) => v as f32,
    }
}

/// Whole, and over windows that start and end anywhere, at the exact rate and at others.
#[test]
fn every_recording_comes_back_with_its_edges_and_values() {
    let files = recordings();
    assert!(files.len() >= 18, "{} recordings", files.len());
    let mut random = fastrand::Rng::with_seed(1);
    let mut wholes = 0;
    for (name, file) in files {
        let whole = Whole::of(&file);
        let length = whole.length;
        let width = whole.channels.len() * 4;
        // What a debug build reads back in a second or so. The windows stand for the rest.
        let short = |ticks: i64| ticks as usize * width < 10_000_000;
        if short(length) {
            assert!(reads_back(&name, &whole, 0..length, None) > 0, "{name}");
            wholes += 1;
        }
        for part in [2, 30, 1000] {
            let start = random.i64(0..length);
            let mut end = (start + 1 + random.i64(0..=length / part)).min(length);
            while !short(end - start) {
                end = start + (end - start) / 10;
            }
            reads_back(&name, &whole, start..end, None);
            let rate = random.u64(1..=whole.timebase.num() / 20 + 1);
            reads_back(&name, &whole, start..end, Some(rate));
        }
    }
    assert!(wholes >= 8, "{wholes} recordings whole");
}

#[test]
fn a_window_anywhere_starts_with_what_each_channel_holds_there() {
    let whole = Whole::of(&tangled());
    let length = whole.length;
    assert!(reads_back("tangled", &whole, 0..length, None) > 10_000);
    let mut random = fastrand::Rng::with_seed(3);
    for _ in 0..300 {
        let start = random.i64(0..length);
        let window = start..(start + random.i64(1..3000)).min(length);
        reads_back("tangled", &whole, window.clone(), None);
        let rate = random.u64(1..MHZ_100 * 2);
        reads_back(
            "tangled",
            &whole,
            window,
            Some(rate / random.u64(1..100) + 1),
        );
    }
    let whole = Whole::of(&live());
    for start in 0..200 {
        reads_back("live", &whole, start..200, None);
        reads_back("live", &whole, start..start + 1, None);
        reads_back("live", &whole, start..200, Some(7_000_001));
    }
}

/// A zip's members, each with its bytes.
fn members(file: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(io::Cursor::new(file)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut member = zip.by_index(i).unwrap();
            assert_eq!(member.last_modified(), Some(zip::DateTime::default()));
            let mut bytes = Vec::new();
            member.read_to_end(&mut bytes).unwrap();
            (member.name().unwrap().into_owned(), bytes)
        })
        .collect()
}

/// `lossy` isn't known before 10, at 40 to 50 and from 80, and `V` before 10, at 30 to 40 and from
/// 70.
#[test]
fn a_loss_keeps_the_level_before_or_takes_the_one_after_and_an_analog_one_is_nan() {
    let (file, written) = export(&lossy(), &[], None, None).unwrap();
    let nan = f32::NAN;
    let volts = [nan, 1.5, 1.5, nan, -0.25, 1e-9, 0.1, nan, nan, nan];
    let volts = volts.iter().flat_map(|v| v.to_le_bytes()).collect();
    let version = env!("CARGO_PKG_VERSION");
    let metadata = format!(
        "[global]\ntickwave version={version}\n\n[device 1]\ncapturefile=logic-1\ntotal probes=2\n\
         samplerate=10000000 Hz\ntotal analog=1\nprobe1=top.lossy\nprobe2=top.clk\nanalog3=V\n\
         unitsize=1\n"
    );
    assert_eq!(
        members(&file),
        [
            ("version".into(), b"2".to_vec()),
            ("metadata".into(), metadata.into_bytes()),
            // 1 up to 20, 0 through the loss that ends in it, and 1 from 60 on; `clk` from 20 to 90.
            ("logic-1-1".into(), vec![1, 1, 2, 2, 2, 2, 3, 3, 3, 1]),
            ("analog-1-3-1".into(), volts),
        ]
    );
    assert_eq!((written.samples, written.unknown), (10, 6));
    assert_eq!((written.channels, written.window), (3, 0..100));
}

/// Channels as asked for, the logic ones numbered first, from the window's start.
#[test]
fn a_window_starts_at_the_first_sample() {
    let (file, written) = export(&lossy(), &["V", "top.clk"], Some(35..95), None).unwrap();
    let (rate, columns) = read(file);
    assert_eq!((rate, written.samples), (20_000_000, 12));
    let [(clk, Column::Logic(levels)), (v, Column::Analog(_))] = &columns[..] else {
        panic!("a logic channel, then an analog one")
    };
    assert_eq!((&**clk, &**v), ("top.clk", "V"));
    assert_eq!(levels.iter().position(|l| !l), Some(11));
    let all = export(&lossy(), &[], Some(-5..500), None).unwrap().1;
    assert_eq!(all.window, 0..100);
    let past = export(&lossy(), &[], Some(100..200), None);
    assert!(matches!(past, Err(Error::NoTime)));
}

#[test]
fn the_rate_is_the_lowest_with_a_sample_at_every_edge() {
    for (rate, edges, start, lowest) in [
        (MHZ_100, &[10, 40, 90][..], 0, 10_000_000),
        (MHZ_100, &[10, 40, 90], 1, MHZ_100),
        (MHZ_100, &[10, 40, 90], 40, 2_000_000),
        (MHZ_100, &[7], 0, MHZ_100),
        (96_000_000, &[32, 64], 0, 3_000_000),
        (96_000_000, &[36, 60], 0, 8_000_000),
        (1, &[1], 0, 1),
        // An edge at each second, and none.
        (1000, &[1000, 4000], 0, 1),
        (MHZ_100, &[], 0, 1),
    ] {
        let one = || vec![wire("D", false, edges, &[], 5000)];
        let file = made(rate, 5000, &Settings::default(), one);
        let (_, written) = export(&file, &[], Some(start..5000), None).unwrap();
        assert_eq!(written.rate, hz(lowest), "{rate} {edges:?} from {start}");
        assert!(!written.late);
    }
}

/// A steady level's samples count too, on both sides of a pause.
#[test]
fn every_analog_sample_has_a_sample() {
    for (first, breaks, lowest) in [
        (0, &[][..], 10_000_000),
        (5, &[], 20_000_000),
        (0, &[(3, 32)], 50_000_000),
        (0, &[(4, 50), (5, 71)], MHZ_100),
    ] {
        let still = || vec![trace("V", first, &[1.0; 6], breaks)];
        let file = made(MHZ_100, 100, &Settings::default(), still);
        let (_, written) = export(&file, &[], None, None).unwrap();
        assert_eq!(written.rate, hz(lowest), "{first} {breaks:?}");
    }
    // At ticks 0, 2, 5 and 7.
    let uneven = || {
        let mut channel = trace("V", 0, &[1.0; 4], &[]);
        if let ChannelData::Analog(a) = &mut channel.data {
            a.period = Ratio::new(5, 2).unwrap();
        }
        vec![channel]
    };
    let file = made(MHZ_100, 10, &Settings::default(), uneven);
    let (_, written) = export(&file, &[], None, None).unwrap();
    assert_eq!(written.rate, hz(MHZ_100));
}

/// `D` is high for 3 ticks from 10, 20 and 38, and `V` has a sample every 10: with a sample every 20,
/// only the pulse at 20 is on one, and the last begins after the last of them.
#[test]
fn a_lower_rate_says_what_fell_between_its_samples() {
    let file = made(MHZ_100, 40, &Settings::default(), || {
        vec![
            wire("D", false, &[10, 13, 20, 23, 38], &[], 40),
            trace("V", 0, &[0.0, 1.0, 2.0, 3.0], &[]),
        ]
    });
    let (sr, written) = export(&file, &[], None, Some(5_000_000)).unwrap();
    assert_eq!(members(&sr)[2].1, [0, 1]);
    assert_eq!((written.samples, written.late), (2, true));
    assert_eq!((written.pulses, written.values), (2, 2));
    let (_, written) = export(&file, &[], None, Some(MHZ_100)).unwrap();
    assert_eq!((written.samples, written.late), (40, false));
    assert_eq!((written.pulses, written.values), (0, 0));
}

#[test]
fn a_pulse_without_width_is_counted() {
    let file = made(MHZ_100, 100, &Settings::default(), || {
        vec![wire("D", false, &[20, 20, 40], &[], 100)]
    });
    let (sr, written) = export(&file, &[], None, None).unwrap();
    assert_eq!(members(&sr)[2].1, [0, 0, 1, 1, 1]);
    assert_eq!((written.pulses, written.late), (1, false));
}

/// 100 s with an edge a nanosecond in.
#[test]
fn a_file_too_large_at_the_exact_rate_names_one_that_would_do() {
    let end = 100_000_000_000;
    let file = made(1_000_000_000, end, &Settings::default(), || {
        vec![wire("D", false, &[1], &[], end), trace("V", 0, &[1.0], &[])]
    });
    let mut out = Vec::new();
    let mut go_on = |_, _| ControlFlow::Continue(());
    let refused = export_sr::write(&file, &[], None, None, &mut out, &mut go_on);
    let Err(Error::TooLarge { rate, bytes, fits }) = refused else {
        panic!("{refused:?}")
    };
    // 5 bytes a sample, and 4 GB at the most.
    assert_eq!((rate, bytes), (hz(1_000_000_000), 500_000_000_000));
    assert_eq!((fits, out.len()), (hz(5_000_000), 0));

    // At a rate asked for, the only limit is what a count holds.
    let far = made(MHZ_100, (1 << 53) - 1, &Settings::default(), || {
        vec![wire("D", false, &[1], &[], (1 << 53) - 1)]
    });
    let mut stop = |_, total| match total == 90_071_992_547_409_910 {
        true => ControlFlow::Break(()),
        false => ControlFlow::Continue(()),
    };
    let mut at = |rate| export_sr::write(&far, &[], None, Some(rate), io::sink(), &mut stop);
    assert!(matches!(at(hz(1_000_000_000)), Err(Error::Stopped)));
    let past = at(hz((1 << 53) - 1));
    let Err(Error::TooLarge { fits, .. }) = past else {
        panic!("{past:?}")
    };
    assert_eq!(fits, hz(100_000_000_000));
}

fn analog(name: &str, samples: Samples, count: u64) -> escapement_tickwave_format::model::Channel {
    channel(
        name,
        ChannelData::Analog(Analog {
            unit: "V".into(),
            first: 0,
            phase: None,
            period: Ratio::ONE,
            count,
            breaks: Vec::new(),
            lost_before: 0,
            lost_after: 0,
            significant: None,
            samples,
        }),
    )
}

/// An f32 holds 24 bits: any code of 16, and a decimal of 6 digits or so.
#[test]
fn a_value_an_f32_cannot_hold_is_counted() {
    let rounded = |samples: fn() -> Samples, count| {
        let file = made(MHZ_100, count as i64, &Settings::default(), || {
            vec![analog("V", samples(), count)]
        });
        export(&file, &[], None, None).unwrap().1.rounded
    };
    let floats = || Samples::F64(Box::new([0.1, 3.3, 3.300_000_1, 0.5, 1e300].into_iter()));
    assert_eq!(rounded(floats, 5), 2);

    let fine = || {
        let coding = IntCoding::new(16, true).with_scale(Exact::new(5, 32768));
        Samples::I64(coding, Box::new([1, -32768, 32767, 12345].into_iter()))
    };
    assert_eq!(rounded(fine, 4), 0);
    // The nearest f32 to a third has other digits, but is far nearer it than half a step.
    let thirds = || {
        let coding = IntCoding::new(16, true).with_scale(Exact::new(-1, 3));
        Samples::I64(coding, Box::new([1, 40, -32768].into_iter()))
    };
    assert_eq!(rounded(thirds, 3), 0);
    let wide = || {
        let coding = IntCoding::new(32, true).with_scale(Exact::new(5, 32768));
        Samples::I64(
            coding,
            Box::new([1, 1 << 24, (1 << 24) + 1, (1 << 30) + 1].into_iter()),
        )
    };
    assert_eq!(rounded(wide, 4), 2);
    let plain = || {
        let coding = IntCoding::new(64, false);
        Samples::U64(
            coding,
            Box::new([1, 1 << 60, (1 << 60) + 1, u64::MAX].into_iter()),
        )
    };
    assert_eq!(rounded(plain, 4), 2);
    let signed = || {
        let coding = IntCoding::new(64, true);
        Samples::I64(coding, Box::new([-1, -(1 << 60) - 1].into_iter()))
    };
    assert_eq!(rounded(signed, 2), 1);
}

#[test]
fn a_channel_that_holds_nothing_is_low_or_nan() {
    let file = made(MHZ_100, 10, &Settings::default(), || {
        vec![
            wire("still", true, &[], &[], 10),
            wire("never known", false, &[], &[], 0),
            trace("no samples", 0, &[], &[]),
        ]
    });
    let (sr, written) = export(&file, &[], None, None).unwrap();
    let members = members(&sr);
    assert_eq!(members[2].1, [1]);
    assert_eq!(members[3].1, f32::NAN.to_le_bytes());
    assert_eq!(written.unknown, 2);
}

#[test]
fn names_come_back_as_they_are() {
    let names = [
        "top.clk", "a b", " a b", "a b  ", " ", "a\tb", "\ta\t", "a\nb\r", "V\u{b5}", "x=y", "#n",
        ";n", "a;b", "[D]", "a\\sb", "\\", "\"D\"", "D", "%", "\u{1}",
    ];
    let file = made(MHZ_100, 10, &Settings::default(), || {
        (names.iter())
            .map(|name| wire(name, true, &[], &[], 10))
            .collect()
    });
    let (_, columns) = read(export(&file, &[], None, None).unwrap().0);
    let read: Vec<&str> = columns.iter().map(|(name, _)| &**name).collect();
    assert_eq!(read, names);
}

/// As `sigrok-cli` splits its own: 4 MiB a member at the most, each of whole samples.
#[test]
fn a_member_holds_4_mib_of_whole_samples() {
    let file = made(MHZ_100, 1_500_000, &Settings::default(), || {
        let mut channels: Vec<_> = (0..17)
            .map(|i| {
                wire(
                    &format!("D{i}"),
                    false,
                    &[i + 1, 1_398_101 + i],
                    &[],
                    1_500_000,
                )
            })
            .collect();
        channels.push(trace("V", 1_048_576, &[1.0, 2.0], &[]));
        channels
    });
    let (sr, _) = export(&file, &[], None, None).unwrap();
    let sizes: Vec<(String, usize)> = (members(&sr).into_iter().skip(2))
        .map(|(name, bytes)| (name, bytes.len()))
        .collect();
    // 17 probes take 3 bytes.
    assert_eq!(
        sizes,
        [
            ("logic-1-1".into(), 4_194_303),
            ("logic-1-2".into(), 305_697),
            ("analog-1-18-1".into(), 4_194_304),
            ("analog-1-18-2".into(), 1_805_696),
        ]
    );
    reads_back("members", &Whole::of(&file), 0..1_500_000, None);
    assert!(sr == export(&file, &[], None, None).unwrap().0);
}

#[test]
fn what_is_not_recorded_is_left_out_by_name() {
    let settings = Settings {
        derived: vec![Derive {
            name: "fall".into(),
            rule: Rule::Difference {
                from: ["V".into(), "W".into()],
            },
        }],
        ..Settings::default()
    };
    let file = made(MHZ_100, 100, &settings, || {
        vec![trace("V", 0, &[1.0], &[]), trace("W", 0, &[2.0], &[])]
    });
    let (_, written) = export(&file, &[], None, None).unwrap();
    assert_eq!(written.channels, 2);
    assert_eq!(written.left_out[0].name, "fall");
}

/// A byte of unused `unitsize` would put every sample after the first in the wrong place.
#[test]
fn a_sample_has_no_more_bytes_than_its_channels_fill() {
    for count in [1, 7, 8, 9, 16, 17] {
        let file = made(MHZ_100, 40, &Settings::default(), || {
            (0..count)
                .map(|i| wire(&format!("D{i}"), i % 3 == 0, &[i + 1, i + 20], &[], 40))
                .collect()
        });
        reads_back(&format!("{count} wires"), &Whole::of(&file), 0..40, None);
    }
}

/// Writes that fail after `left` bytes, and how many came after that.
struct Full {
    left: usize,
    after: usize,
}

impl Write for &mut Full {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.left == 0 {
            self.after += 1;
            return Err(io::ErrorKind::StorageFull.into());
        }
        let n = bytes.len().min(self.left);
        self.left -= n;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// An export that ends early must not leave a file that reads as whole.
#[test]
fn an_export_that_stops_or_fails_does_not_finish_the_zip() {
    let end = 20_000_000;
    let file = made(MHZ_100, end, &Settings::default(), || {
        vec![wire("D", false, &[1, end - 1], &[], end)]
    });
    let (whole, _) = export(&file, &[], None, None).unwrap();
    let finished = |zip: &[u8]| zip.windows(4).any(|w| w == b"PK\x05\x06");
    assert!(finished(&whole));

    let mut out = Vec::new();
    let mut seen = Vec::new();
    let stopped = export_sr::write(&file, &[], None, None, &mut out, &mut |done, total| {
        seen.push((done, total));
        match done > 8_000_000 {
            true => ControlFlow::Break(()),
            false => ControlFlow::Continue(()),
        }
    });
    assert!(matches!(stopped, Err(Error::Stopped)));
    assert_eq!(seen.last(), Some(&(8_388_608, end)));
    assert!(!out.is_empty() && whole.starts_with(&out) && !finished(&out));

    let file = made(MHZ_100, 100_000, &Settings::default(), || {
        vec![wire("D", false, &[1, 99_999], &[], 100_000)]
    });
    for left in 0..export(&file, &[], None, None).unwrap().0.len() {
        let mut full = Full { left, after: 0 };
        let mut go_on = |_, _| ControlFlow::Continue(());
        let failed = export_sr::write(&file, &[], None, None, &mut full, &mut go_on);
        let Err(Error::Io(e)) = failed else {
            panic!("{left}: {failed:?}")
        };
        assert_eq!(e.kind(), io::ErrorKind::StorageFull, "{left}");
        assert_eq!(full.after, 1, "{left}");
    }
}

/// Interrupts every other write, and fails to flush where `full`.
struct Fitful {
    out: Vec<u8>,
    calls: usize,
    full: bool,
}

impl Write for &mut Fitful {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.calls += 1;
        match self.calls % 2 {
            1 => Err(io::ErrorKind::Interrupted.into()),
            _ => self.out.write(bytes),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.full {
            true => Err(io::ErrorKind::StorageFull.into()),
            false => Ok(()),
        }
    }
}

#[test]
fn an_interrupted_write_goes_on_and_a_failed_flush_is_an_error() {
    let file = made(MHZ_100, 100, &Settings::default(), || {
        vec![wire("D", false, &[1], &[], 100)]
    });
    let whole = export(&file, &[], None, None).unwrap().0;
    for full in [false, true] {
        let mut out = Fitful {
            out: Vec::new(),
            calls: 0,
            full,
        };
        let mut go_on = |_, _| ControlFlow::Continue(());
        let done = export_sr::write(&file, &[], None, None, &mut out, &mut go_on);
        assert_eq!(done.is_err(), full);
        assert!(out.out == whole);
    }
}
