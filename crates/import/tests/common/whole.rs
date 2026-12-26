//! What an export of a recording should hold, from every edge and sample of the recording; and
//! recordings to export.

use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;
use std::ops::Range;
use std::path::PathBuf;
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
use escapement_tickwave_import::recording;

pub struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

/// What a channel holds from each time on.
pub type Events = Vec<(i64, Held)>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    Unknown,
    Level(bool),
    Real(Sample),
}

/// `events` over `window`, only where they change what is held: at one time the last holds, and
/// before the first nothing is known.
pub fn steps(events: impl IntoIterator<Item = (i64, Held)>, window: Range<i64>) -> Events {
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
pub fn levels(d: Digital, start: i64) -> Events {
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
pub fn events(footer: &Footer, c: usize, channel: Channel) -> Events {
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

/// A recording, with the events of each channel from every edge and sample of it.
pub struct Whole {
    pub file: Vec<u8>,
    pub timebase: Ratio,
    pub length: i64,
    /// Each by its name, and whether it is analog.
    pub channels: Vec<(String, bool, Events)>,
}

impl Whole {
    pub fn of(file: &[u8]) -> Self {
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

/// The recordings of the repository that this version reads whole, one of each content: a bundled
/// copy has its recording's.
pub fn recordings() -> Vec<(String, Vec<u8>)> {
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

pub fn channel(name: &str, data: ChannelData) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        data,
        shaping: Shaping::default(),
    }
}

pub fn wire(
    name: &str,
    initial: bool,
    edges: &[i64],
    gaps: &[(i64, i64, bool)],
    end: i64,
) -> Channel {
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
pub fn trace(name: &str, first: i64, values: &[f32], breaks: &[(u64, i64)]) -> Channel {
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
pub fn made(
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

pub const MHZ_100: u64 = 100_000_000;

/// Channels of many gaps, breaks and small blocks, as recorded and moved and cut.
pub fn tangled() -> Vec<u8> {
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
    made(MHZ_100, LENGTH, &settings, channels)
}

/// A live recorder's blocks end where it flushes them: within a sample's time, a gap or a pause, and
/// where a gap ends. 200 ticks.
pub fn live() -> Vec<u8> {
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
    file
}

/// 100 ticks: `lossy` unknown at 0..10, 40..50 and from 80, `clk` with an edge where `lossy` has
/// one, and `V` with a sample lost at 30..40 and none before 10 or after 70.
pub fn lossy() -> Vec<u8> {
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
