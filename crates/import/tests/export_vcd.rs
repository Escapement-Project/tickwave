//! Recordings written as VCDs: read back by this crate's VCD reader, whose wires must be the
//! recording's, and by the few lines of `Dump::of` for what it doesn't read, the reals.

mod common;

use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;
use std::ops::{ControlFlow, Range};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceHeader,
};
use escapement_tickwave_format::model::{
    Analog, Break, Channel, ChannelData, Digital, Gap, Ratio, Recording, Sample, Samples, Shaping,
    Source, SourceFormat,
};
use escapement_tickwave_format::samples::value_f64;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_import::convert::{self, Pass, Progress, Settings, Step};
use escapement_tickwave_import::derive::{Derive, Rule};
use escapement_tickwave_import::export_vcd::{self, Error, Written};
use escapement_tickwave_import::{recording, vcd};

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

fn export(
    file: &Vec<u8>,
    channels: &[&str],
    window: Option<Range<i64>>,
) -> Result<(String, Written), Error> {
    let channels: Vec<String> = channels.iter().map(|&c| c.into()).collect();
    let mut out = Vec::new();
    let mut go_on = |_, _| ControlFlow::Continue(());
    let written = export_vcd::write(file, &channels, window, &mut out, &mut go_on)?;
    Ok((String::from_utf8(out).unwrap(), written))
}

/// What a channel holds from each time on.
type Events = Vec<(i64, Held)>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    Unknown,
    Level(bool),
    Real(Sample),
}

/// `events` over `window`, only where they change what is held: at one time the last holds, and
/// before the first nothing is known.
fn steps(events: impl IntoIterator<Item = (i64, Held)>, window: Range<i64>) -> Events {
    let mut at = BTreeMap::from([(window.start, Held::Unknown)]);
    for (t, held) in events {
        if t < window.end {
            at.insert(t.max(window.start), held);
        }
    }
    let mut steps: Events = at.into_iter().collect();
    steps.dedup_by_key(|(_, held)| *held);
    steps
}

/// A digital channel's events, by source tick, from `start`.
fn levels(d: Digital, start: i64) -> Events {
    let mut level = d.initial;
    let mut events = vec![(start, Held::Level(level))];
    let mut gaps = d.gaps.into_iter().peekable();
    for edge in d.edges.map(Some).chain([None]) {
        while let Some(g) = gaps.next_if(|g| edge.is_none_or(|e| g.from < e)) {
            level = g.level;
            events.extend([(g.from, Held::Unknown), (g.to, Held::Level(level))]);
        }
        if let Some(e) = edge {
            level = !level;
            events.push((e, Held::Level(level)));
        }
    }
    events.push((d.end, Held::Unknown));
    events
}

/// Channel `c`'s events on the recording's axis, from every edge and sample of it.
fn events(footer: &Footer, c: usize, channel: Channel) -> Events {
    let map = footer.mapping(c).unwrap();
    let kept = channel.shaping.kept;
    let a = match channel.data {
        ChannelData::Digital(d) => {
            let mut events = levels(d, footer.channel_start(c).unwrap());
            for (t, _) in &mut events {
                *t = map.axis(*t).unwrap();
            }
            return events;
        }
        ChannelData::Analog(a) => a,
    };
    let coding = a.samples.int_coding();
    let grid = footer.grid(c).unwrap();
    let cap = kept.map(|k| i128::from(k.to) * i128::from(grid.d()));
    let mut events = Vec::new();
    for (i, sample) in (0..).zip(a.samples.into_samples()) {
        let held = match (sample, coding) {
            (Sample::F32(v), _) if v.is_nan() => Held::Unknown,
            (Sample::F64(v), _) if v.is_nan() => Held::Unknown,
            (s, Some(int)) if int.scale.is_some() || int.offset.is_some() => {
                Held::Real(Sample::F64(value_f64(s, AnalogCoding::Int(int))))
            }
            (s, _) => Held::Real(s),
        };
        events.push((footer.sample_axis_tick(c, i).unwrap(), held));
        let end = (grid.sample_time(a.first, &a.breaks, a.count, i, cap)).unwrap();
        let end = map.axis_place(end.end, grid.d()).unwrap();
        if i + 1 == a.count || end < footer.sample_axis_tick(c, i + 1).unwrap() {
            events.push((end, Held::Unknown));
        }
    }
    events
}

/// A VCD's variables by name, each with its value changes as they are written.
#[derive(Default)]
struct Dump {
    vars: Vec<(String, Vec<(i64, String)>)>,
    first: i64,
    last: i64,
}

impl Dump {
    fn of(text: &str) -> Self {
        let mut dump = Self {
            first: -1,
            ..Self::default()
        };
        let (mut scopes, mut ids) = (Vec::new(), Vec::new());
        for line in text.lines() {
            let words: Vec<&str> = line.split(' ').collect();
            match &words[..] {
                ["$scope", "module", name, "$end"] => scopes.push(*name),
                ["$upscope", "$end"] => drop(scopes.pop().unwrap()),
                ["$var", _, _, id, name, "$end"] => {
                    ids.push(*id);
                    let name = [&scopes[..], &[name]].concat().join(".");
                    dump.vars.push((name, Vec::new()));
                }
                [word, ..] if word.starts_with('$') => {}
                [time] if time.starts_with('#') => {
                    dump.last = time[1..].parse().unwrap();
                    if dump.first < 0 {
                        dump.first = dump.last;
                    }
                }
                _ => {
                    let (value, id) = match line.strip_prefix('r') {
                        Some(real) => real.split_once(' ').unwrap(),
                        None => line.split_at(1),
                    };
                    let var = ids.iter().position(|i| *i == id).unwrap();
                    dump.vars[var].1.push((dump.last, value.into()));
                }
            }
        }
        dump
    }
}

/// A recording, with the events of each channel from every edge and sample of it.
struct Whole {
    file: Vec<u8>,
    timebase: Ratio,
    length: i64,
    /// Each by its name, and whether it is analog.
    channels: Vec<(String, bool, Events)>,
}

impl Whole {
    fn of(file: &[u8]) -> Self {
        let file = file.to_vec();
        let mut footer = Footer::parse_file(&file).unwrap();
        footer.load_lists(recording::fetch(&file)).unwrap();
        let (header, recording) = recording::read(Arc::new(file.clone())).unwrap();
        let channels = (recording.channels.into_iter().enumerate())
            .map(|(c, channel)| {
                let analog = matches!(channel.data, ChannelData::Analog(_));
                (channel.name.clone(), analog, events(&footer, c, channel))
            })
            .collect();
        Self {
            file,
            timebase: header.timebase,
            length: header.length,
            channels,
        }
    }
}

/// Holds the VCD of `whole`'s `window` against it. How many changes that has.
fn reads_back(name: &str, whole: &Whole, window: Range<i64>) -> usize {
    let file = &whole.file;
    let (text, written) = export(file, &[], Some(window.clone())).unwrap();
    let name = format!("{name} {window:?} {:?}", written.timescale);
    let (n, unit) = written.timescale;
    let units = [
        ("s", 0),
        ("ms", 3),
        ("us", 6),
        ("ns", 9),
        ("ps", 12),
        ("fs", 15),
    ];
    let places = units.iter().find(|(u, _)| *u == unit).unwrap().1;

    let num = i128::from(whole.timebase.den()) * 10i128.pow(places);
    let den = i128::from(whole.timebase.num()) * i128::from(n);
    let time = |tick: i64| {
        let place = i128::from(tick) * num;
        assert!(written.error > 0 || place % den == 0, "{name}: {tick}");
        ((2 * place + den).div_euclid(2 * den)) as i64
    };
    let (first, last) = (time(window.start), time(window.end));

    let dump = Dump::of(&text);
    assert_eq!((dump.first, dump.last), (first, last), "{name}");
    let read = vcd::read_from(text.as_bytes(), "out.vcd");
    let mut wires = BTreeMap::new();
    if let Ok(read) = read {
        assert_eq!(read.recording.length, last - first, "{name}");
        for channel in read.recording.channels {
            let ChannelData::Digital(d) = channel.data else {
                panic!("{name}: a wire")
            };
            let events = levels(d, 0).into_iter().map(|(t, held)| (t + first, held));
            wires.insert(channel.name, steps(events, first..last));
        }
    }
    let mut changes = 0;
    assert!(written.renamed.is_empty(), "{name}");
    assert_eq!(dump.vars.len(), whole.channels.len(), "{name}");
    for ((channel, analog, events), (var, values)) in whole.channels.iter().zip(&dump.vars) {
        assert_eq!(channel, var, "{name}");
        let name = format!("{name} {var}");
        let held = steps(events.iter().copied(), window.clone());
        let held = steps(held.into_iter().map(|(t, h)| (time(t), h)), first..last);
        changes += held.len() - 1;
        if *analog {
            assert_eq!(values.len(), held.len(), "{name}");
            for ((t, held), (at, value)) in held.iter().zip(values) {
                let same = match held {
                    Held::Real(Sample::F32(v)) => value.parse() == Ok(*v),
                    Held::Real(Sample::F64(v)) => value.parse() == Ok(*v),
                    Held::Real(Sample::I64(v)) => value.parse() == Ok(*v),
                    Held::Real(Sample::U64(v)) => value.parse() == Ok(*v),
                    _ => value == "nan",
                };
                assert!(t == at && same, "{name}: {held:?} at {t}, {value} at {at}");
            }
        } else if held == [(first, Held::Unknown)] {
            // The reader leaves out a signal that is never 0 or 1.
            assert_eq!(wires.get(var), None, "{name}");
        } else {
            assert_eq!(wires.get(var), Some(&held), "{name}");
        }
    }
    changes
}

/// The recordings of the repository that this version reads whole, one of each content: a bundled
/// copy has its recording's.
fn recordings() -> Vec<(String, Vec<u8>)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let folders = [
        "web/fixtures",
        "testdata/charts",
        "testdata/decoders",
        "testdata/repair",
    ];
    let mut files = Vec::new();
    for folder in folders {
        for entry in std::fs::read_dir(root.join(folder)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "tickwave") {
                let file = std::fs::read(&path).unwrap();
                if recording::read(Arc::new(file.clone())).is_ok() {
                    files.push((path.file_name().unwrap().display().to_string(), file));
                }
            }
        }
    }
    files.sort();
    let mut seen = HashSet::new();
    files.retain(|(_, file)| seen.insert(Footer::parse_file(file).unwrap().header.content_id));
    files
}

/// Whole, and over windows that start and end anywhere, some within one block.
#[test]
fn every_recording_comes_back_with_its_edges_gaps_and_values() {
    let files = recordings();
    assert!(files.len() >= 18, "{} recordings", files.len());
    let mut random = fastrand::Rng::with_seed(1);
    for (name, file) in files {
        let whole = Whole::of(&file);
        let length = whole.length;
        let events: usize = whole.channels.iter().map(|c| c.2.len()).sum();
        // The 20 million edges of `burst` take a debug build a minute: its windows stand for it.
        if events < 1_000_000 {
            assert!(reads_back(&name, &whole, 0..length) > 0, "{name}");
        }
        for part in [2, 30, 1000] {
            let start = random.i64(0..length);
            let end = start + 1 + random.i64(0..=length / part);
            reads_back(&name, &whole, start..end.min(length));
        }
    }
}

/// A live recorder's blocks end where it flushes them: within a sample's time, a gap or a pause, and
/// where a gap ends.
#[test]
fn a_block_may_start_anywhere() {
    let timebase = Ratio::integer(MHZ_100).unwrap();
    let analog = DeclaredKind::analog("V".into(), Ratio::integer(20).unwrap(), AnalogCoding::F32);
    let declaration = Declaration::new(
        timebase,
        vec![
            DeclaredChannel::new("D".into(), DeclaredKind::digital(false)),
            DeclaredChannel::new("V".into(), analog),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    );
    let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
    w.run(1, 5, 0).unwrap();
    w.edge(0, 30).unwrap();
    for v in [0.0f32, 0.5, 1.0] {
        w.sample(1, v).unwrap();
    }
    w.flush(55).unwrap();
    w.flush(63).unwrap();
    for (from, to, level) in [(60, 90, true), (150, 171, false)] {
        w.gap(0, Gap { from, to, level }).unwrap();
        w.flush(to).unwrap();
    }
    w.run(1, 175, 1).unwrap();
    w.sample(1, 0.5f32).unwrap();
    w.flush(180).unwrap();
    w.edge(0, 181).unwrap();
    let mut file = w.take_output();
    file.extend(w.finish(200, &[190], Finish::default()).unwrap().tail);
    let whole = Whole::of(&file);
    for start in 0..200 {
        for end in [start + 1, 200] {
            reads_back("live", &whole, start..end);
        }
    }
}

fn channel(name: &str, data: ChannelData) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        data,
        shaping: Shaping::default(),
    }
}

fn wire(name: &str, initial: bool, edges: &[i64], gaps: &[(i64, i64, bool)], end: i64) -> Channel {
    let edges = edges.to_vec();
    channel(
        name,
        ChannelData::Digital(Digital {
            initial,
            end,
            count: edges.len() as u64,
            edges: Box::new(edges.into_iter()),
            gaps: (gaps.iter())
                .map(|&(from, to, level)| Gap { from, to, level })
                .collect(),
        }),
    )
}

/// A sample every 10 ticks from `first`, `breaks` each an index and the tick it goes on at.
fn trace(name: &str, first: i64, values: &[f32], breaks: &[(u64, i64)]) -> Channel {
    let values = values.to_vec();
    channel(
        name,
        ChannelData::Analog(Analog {
            unit: "V".into(),
            first,
            phase: None,
            period: Ratio::integer(10).unwrap(),
            count: values.len() as u64,
            breaks: (breaks.iter())
                .map(|&(index, tick)| Break::new(index, tick, 1))
                .collect(),
            lost_before: 0,
            lost_after: 0,
            significant: None,
            samples: Samples::F32(Box::new(values.into_iter())),
        }),
    )
}

/// A recording of `length` ticks at `rate`, encoded.
fn made(
    rate: u64,
    length: i64,
    settings: &Settings,
    channels: impl Fn() -> Vec<Channel>,
) -> Vec<u8> {
    let timebase = Ratio::integer(rate).unwrap();
    let open = || {
        Ok(Recording {
            timebase,
            length,
            channels: channels(),
            derived: Vec::new(),
            sources: vec![Source::new(SourceFormat::Other("test".into()), timebase)],
        })
    };
    let mut out = Cursor::new(Vec::new());
    convert::convert(&open, settings, &Quiet, &mut out).unwrap();
    out.into_inner()
}

const MHZ_100: u64 = 100_000_000;

/// Channels of many gaps, breaks and small blocks, as recorded and moved and cut, over windows
/// that start anywhere: within a gap, in the block after one, or past a run's last sample.
#[test]
fn a_window_anywhere_starts_with_what_each_channel_holds_there() {
    const LENGTH: i64 = 60_000;
    let channels = || {
        let mut random = fastrand::Rng::with_seed(2);
        let (mut edges, mut gaps, mut t) = (Vec::new(), Vec::new(), 0);
        while t < LENGTH - 500 {
            t += random.i64(1..20);
            if random.u8(0..30) == 0 {
                let to = t + random.i64(1..200);
                gaps.push((t, to, random.bool()));
                t = to;
            } else {
                edges.push(t);
            }
        }
        let (mut values, mut breaks, mut t) = (Vec::new(), Vec::new(), 40);
        while t < LENGTH - 500 {
            if random.u8(0..60) == 0 {
                t += random.i64(1..40);
                breaks.push((values.len() as u64, t));
            }
            values.push([0.0, 0.5, 1.25][random.usize(0..3)]);
            t += 10;
        }
        breaks.retain(|b| b.0 > 0);
        vec![
            wire("D", true, &edges, &gaps, LENGTH - 100),
            wire("cut_D", true, &edges, &gaps, LENGTH - 100),
            trace("V", 40, &values, &breaks),
            trace("cut_V", 40, &values, &breaks),
        ]
    };
    let settings = Settings {
        offsets: vec![
            ("cut_D".into(), "-70".into()),
            ("cut_V".into(), "35".into()),
        ],
        keeps: vec![
            ("cut_D".into(), Some("5000".into()), Some("41234".into())),
            ("cut_V".into(), Some("5000".into()), Some("41234".into())),
        ],
        block_kib: 1,
        ..Settings::default()
    };
    let whole = Whole::of(&made(MHZ_100, LENGTH, &settings, channels));
    assert!(reads_back("tangled", &whole, 0..LENGTH) > 10_000);
    let mut random = fastrand::Rng::with_seed(3);
    for _ in 0..300 {
        let start = random.i64(0..LENGTH);
        let end = (start + random.i64(1..3000)).min(LENGTH);
        reads_back("tangled", &whole, start..end);
    }
}

/// 100 ticks: `lossy` unknown at 0..10, 40..50 and from 80, `clk` with an edge where `lossy` has
/// one, and `V` with a sample lost at 30..40 and none before 10 or after 70.
fn lossy() -> Vec<u8> {
    made(MHZ_100, 100, &Settings::default(), || {
        vec![
            wire(
                "top.lossy",
                false,
                &[20, 60],
                &[(0, 10, true), (40, 50, false)],
                80,
            ),
            wire("top.clk", false, &[20, 90], &[], 100),
            trace("V", 10, &[1.5, 1.5, -0.25, 1e-9, 0.1], &[(2, 40)]),
        ]
    })
}

/// The part of a dump past its version, which the release changes.
fn body(text: &str) -> &str {
    text.split_once('\n').unwrap().1
}

#[test]
fn a_loss_at_the_start_the_middle_and_the_end_is_unknown_there() {
    let file = lossy();
    let (text, written) = export(&file, &[], None).unwrap();
    assert_eq!(
        body(&text),
        "$timescale 10 ns $end\n\
         $scope module top $end\n\
         $var wire 1 ! lossy $end\n\
         $var wire 1 \" clk $end\n\
         $upscope $end\n\
         $var real 64 # V $end\n\
         $enddefinitions $end\n\
         #0\n$dumpvars\nx!\n0\"\nrnan #\n$end\n\
         #10\n1!\nr1.5 #\n\
         #20\n0!\n1\"\n\
         #30\nrnan #\n\
         #40\nx!\nr-0.25 #\n\
         #50\n0!\nr1e-9 #\n\
         #60\n1!\nr0.1 #\n\
         #70\nrnan #\n\
         #80\nx!\n\
         #90\n0\"\n\
         #100\n"
    );
    assert_eq!((written.error, written.hidden, written.channels), (0, 0, 3));
    reads_back("lossy", &Whole::of(&file), 0..100);
}

#[test]
fn a_window_keeps_the_recordings_times_and_starts_with_each_level() {
    let (text, written) = export(&lossy(), &["V", "top.clk"], Some(45..85)).unwrap();
    assert_eq!(written.window, 45..85);
    assert_eq!(
        body(&text),
        "$timescale 10 ns $end\n\
         $var real 64 ! V $end\n\
         $scope module top $end\n\
         $var wire 1 \" clk $end\n\
         $upscope $end\n\
         $enddefinitions $end\n\
         #45\n$dumpvars\nr-0.25 !\n1\"\n$end\n\
         #50\nr1e-9 !\n\
         #60\nr0.1 !\n\
         #70\nrnan !\n\
         #85\n"
    );
    assert_eq!(
        export(&lossy(), &[], Some(-5..500)).unwrap().1.window,
        0..100
    );
    assert!(matches!(
        export(&lossy(), &[], Some(100..200)),
        Err(Error::NoTime)
    ));
}

/// The coarsest timescale each tick is a whole number of.
#[test]
fn times_are_exact_on_the_coarsest_timescale_that_holds_them() {
    for (rate, timescale, second) in [
        (1, (1, "s"), 1),
        (10, (100, "ms"), 1),
        (400, (100, "us"), 25),
        (24_000_000 / 3, (1, "ns"), 125),
        (MHZ_100, (10, "ns"), 1),
        (1_000_000_000, (1, "ns"), 1),
        (8_000_000_000, (1, "ps"), 125),
    ] {
        let one = || vec![wire("D", false, &[1], &[], 100)];
        let file = made(rate, 100, &Settings::default(), one);
        let (text, written) = export(&file, &[], None).unwrap();
        assert_eq!((written.timescale, written.error), (timescale, 0), "{rate}");
        assert!(
            text.contains(&format!("\n#{second}\n1!\n")),
            "{rate}: {text}"
        );
    }
}

#[test]
fn a_rate_no_timescale_holds_is_rounded_in_order_and_says_by_how_much() {
    let edges: Vec<i64> = (1..=960).collect();
    let one = || vec![wire("D", false, &edges, &[], 961)];
    let short = made(96_000_000, 961, &Settings::default(), one);
    let (text, written) = export(&short, &[], None).unwrap();
    // A tick is 10416666 2/3 fs.
    assert_eq!((written.timescale, written.error), ((1, "fs"), 334));
    assert!(text.contains("\n#10416667\n1!\n#20833333\n0!\n#31250000\n1!\n"));
    assert_eq!(reads_back("96 MHz", &Whole::of(&short), 0..961), 960);

    // 100 s: more fs than a recording holds ticks.
    let long = made(96_000_000, 9_600_000_000, &Settings::default(), one);
    let (_, written) = export(&long, &[], None).unwrap();
    assert_eq!((written.timescale, written.error), ((100, "fs"), 33_334));
    assert_eq!(written.hidden, 0);
}

/// 3 years: a time of 100 ns holds 9 ticks or so.
#[test]
fn ticks_closer_than_the_timescale_share_a_time_up_to_the_window() {
    let end = (1 << 53) - 1;
    let file = made(96_000_000, end, &Settings::default(), || {
        vec![wire(
            "D",
            false,
            &[end - 4, end - 3, end - 2, end - 1],
            &[],
            end,
        )]
    });
    let (text, written) = export(&file, &[], Some(0..end - 1)).unwrap();
    assert_eq!((written.timescale, written.hidden), ((100, "ns"), 2));
    let end = Dump::of(&text).last;
    assert!(
        text.ends_with(&format!("$end\n#{end}\n1!\n#{end}\n")),
        "{text}"
    );
}

/// 285 years at 1 GS/s: a tick is a whole number of nanoseconds, but one of the next finer units
/// would pass what a recording holds.
#[test]
fn the_longest_recording_keeps_its_ticks() {
    let end = (1 << 53) - 1;
    let file = made(1_000_000_000, end, &Settings::default(), || {
        vec![wire("D", false, &[end - 1], &[], end)]
    });
    reads_back("long", &Whole::of(&file), 0..end);
}

#[test]
fn names_come_back_or_are_said_to_have_changed_and_none_is_shared() {
    let names = [
        "top.clk",
        "one.d",
        "two.d",
        "a b",
        "a_b",
        "a\tb",
        "top.sub.d",
        "top.x",
        "D[3]",
        ".",
        "V\u{b5}",
        "$end",
        "x.$end",
    ];
    let file = made(MHZ_100, 10, &Settings::default(), || {
        (names.iter())
            .map(|name| wire(name, true, &[], &[], 10))
            .collect()
    });
    let (text, written) = export(&file, &[], None).unwrap();
    let renamed: Vec<(&str, &str)> = (written.renamed.iter())
        .map(|(a, b)| (&**a, &**b))
        .collect();
    assert_eq!(
        renamed,
        [
            ("a b", "a_b_2"),
            ("a\tb", "a_b_3"),
            (".", "_._"),
            ("V\u{b5}", "V_"),
            ("$end", "_end"),
            ("x.$end", "x._end"),
        ]
    );
    let read = vcd::read_from(text.as_bytes(), "out.vcd").unwrap();
    let read: Vec<&str> = (read.recording.channels.iter()).map(|c| &*c.name).collect();
    let expected = names.map(|name| {
        let renamed = renamed.iter().find(|(from, _)| *from == name);
        renamed.map_or(name, |(_, to)| *to)
    });
    assert_eq!(read, expected);
}

/// More than the 94 of one character.
#[test]
fn each_of_many_channels_has_its_own_code() {
    let file = made(MHZ_100, 300, &Settings::default(), || {
        (0..200)
            .map(|i| wire(&format!("D{i}"), false, &[i + 1], &[], 300))
            .collect()
    });
    reads_back("many", &Whole::of(&file), 0..300);
}

/// Kept from 15 to 47 and moved 3 later: the sample at 40 holds to the cut, not to 50.
#[test]
fn a_cut_channel_is_known_to_its_cut() {
    let settings = Settings {
        offsets: vec![("V".into(), "3".into())],
        keeps: vec![("V".into(), Some("15".into()), Some("47".into()))],
        ..Settings::default()
    };
    let file = made(MHZ_100, 100, &settings, || {
        vec![
            wire("D", false, &[], &[], 100),
            trace("V", 0, &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0], &[]),
        ]
    });
    let (text, _) = export(&file, &["V"], None).unwrap();
    let (_, changes) = text.split_once("$dumpvars\n").unwrap();
    assert_eq!(
        changes,
        "rnan !\n$end\n#23\nr2 !\n#33\nr3 !\n#43\nr4 !\n#50\nrnan !\n#100\n"
    );
}

#[test]
fn a_channel_that_holds_nothing_is_written_as_what_it_is() {
    let file = made(MHZ_100, 10, &Settings::default(), || {
        vec![
            wire("still", true, &[], &[], 10),
            wire("never known", true, &[], &[], 0),
            trace("no samples", 0, &[], &[]),
        ]
    });
    let (text, _) = export(&file, &[], None).unwrap();
    let (_, changes) = text.split_once("$enddefinitions $end\n").unwrap();
    assert_eq!(changes, "#0\n$dumpvars\n1!\nx\"\nrnan #\n$end\n#10\n");
}

#[test]
fn a_pulse_without_width_is_counted() {
    let file = made(MHZ_100, 100, &Settings::default(), || {
        vec![wire("D", false, &[20, 20, 40], &[], 100)]
    });
    let (text, written) = export(&file, &[], None).unwrap();
    assert!(text.ends_with("$end\n#40\n1!\n#100\n"), "{text}");
    assert_eq!(written.hidden, 2);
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
    let (text, written) = export(&file, &[], None).unwrap();
    assert_eq!((written.channels, Dump::of(&text).vars.len()), (2, 2));
    let [fall] = &written.left_out[..] else {
        panic!("{:?}", written.left_out)
    };
    assert_eq!(
        (&*fall.name, &*fall.reason),
        ("fall", "it is worked out from V and W, not recorded")
    );
    let said = |channels: &[&str]| export(&file, channels, None).unwrap_err().to_string();
    assert_eq!(
        said(&["fall"]),
        "there is no channel to write; fall: it is worked out from V and W, not recorded"
    );
    assert_eq!(
        said(&["V", "U"]),
        "no channel \"U\"; the recording has [\"V\", \"W\", \"fall\"]"
    );
    assert_eq!(said(&["V", "V"]), "channel \"V\" is asked for twice");
}

/// The fixture with channels this version can't read gives the rest.
#[test]
fn an_unavailable_channel_is_left_out_by_name() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/unavailable.tickwave");
    let file = std::fs::read(path).unwrap();
    let footer = Footer::parse_file(&file).unwrap();
    let (there, not): (Vec<_>, Vec<_>) =
        (0..footer.header.channels.len()).partition(|&c| footer.available(c));
    assert!(!there.is_empty() && !not.is_empty());
    let (text, written) = export(&file, &[], None).unwrap();
    let name = |c: &usize| footer.header.channels[*c].name.clone();
    let vars: Vec<String> = Dump::of(&text).vars.into_iter().map(|v| v.0).collect();
    assert_eq!(vars, there.iter().map(name).collect::<Vec<_>>());
    for c in &not {
        let left_out = written.left_out.iter().find(|s| s.name == name(c));
        assert!(left_out.unwrap().reason.contains("later version"));
    }
}

#[test]
fn an_export_stops_when_told() {
    let edges: Vec<i64> = (1..1_000_000).collect();
    let file = made(MHZ_100, 1_000_000, &Settings::default(), || {
        vec![wire("D", false, &edges, &[], 1_000_000)]
    });
    let (mut calls, mut out) = (0, Vec::new());
    let stopped = export_vcd::write(&file, &[], None, &mut out, &mut |done, total| {
        assert!((0..total).contains(&done) && total == 1_000_000, "{done}");
        calls += 1;
        match done > 300_000 {
            true => ControlFlow::Break(()),
            false => ControlFlow::Continue(()),
        }
    });
    assert!(matches!(stopped, Err(Error::Stopped)));
    let last = Dump::of(String::from_utf8_lossy(&out).rsplit_once("\n#").unwrap().0).last;
    assert!((200_000..500_000).contains(&last), "{last} after {calls}");
}

#[test]
fn a_damaged_recording_is_refused() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
    let mut crafted = 0;
    for entry in std::fs::read_dir(dir.join("crafted")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "tickwave") {
            let refused = export(&std::fs::read(&path).unwrap(), &[], None);
            assert!(matches!(refused, Err(Error::Unreadable(_))), "{path:?}");
            crafted += 1;
        }
    }
    assert!(crafted >= 5);
}
