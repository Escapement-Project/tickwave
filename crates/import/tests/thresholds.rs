//! Digital channels worked out from analog ones: in a conversion, in a finished recording, and
//! through a merge and a stretch.

use std::io::Cursor;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::header::{Derived, Header, Op};
use escapement_tickwave_format::model::{
    Analog, Break, Channel, ChannelData, Digital, Gap, Grid, Levels, Ratio, Recording, Samples,
    Shaping, Source, SourceFormat,
};
use escapement_tickwave_format::verify::verify;
use escapement_tickwave_import::convert::{self, Pass, Progress, Settings, Step};
use escapement_tickwave_import::derive::{Derive, Rule};
use escapement_tickwave_import::merge::trim::trim;
use escapement_tickwave_import::merge::worked::{Change, worked};
use escapement_tickwave_import::merge::{self, Input, InputSettings};
use escapement_tickwave_import::recording::read;
use escapement_tickwave_look::thresholds::Thresholds;
use escapement_tickwave_look::{Crossings, Tails};
use escapement_tickwave_view as view;

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

fn between(name: &str, from: &str, low: &str, high: &str) -> Derive {
    Derive {
        name: name.into(),
        rule: Rule::Levels {
            from: from.into(),
            low: low.into(),
            high: high.into(),
        },
    }
}

fn sensor(name: &str, from: &str) -> Derive {
    Derive {
        name: name.into(),
        rule: Rule::Sensor {
            from: from.into(),
            output: "100 mV".into(),
            reading: "1 mA".into(),
            zero: None,
        },
    }
}

fn two(name: &str, a: &str, b: &str, of: fn([String; 2]) -> Rule) -> Derive {
    Derive {
        name: name.into(),
        rule: of([a.into(), b.into()]),
    }
}

fn channel(name: &str, data: ChannelData) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data,
        shaping: Shaping::default(),
    }
}

/// Samples of a channel in volts, 1 us apart from tick 0 but for `breaks`.
fn analog(name: &str, period: Ratio, breaks: Vec<Break>, samples: Vec<f32>) -> Channel {
    channel(
        name,
        ChannelData::Analog(Analog {
            unit: "V".into(),
            first: 0,
            phase: None,
            period,
            count: samples.len() as u64,
            breaks,
            lost_before: 0,
            lost_after: 0,
            significant: None,
            samples: Samples::F32(Box::new(samples.into_iter())),
        }),
    )
}

fn recording(channels: Vec<Channel>, length: i64) -> Recording {
    let timebase = Ratio::integer(1_000_000).unwrap();
    Recording {
        timebase,
        length,
        channels,
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Vcd, timebase)],
    }
}

/// Four samples of each value, a tick apart.
fn steps(values: &[f32]) -> Vec<f32> {
    values.iter().flat_map(|&v| [v; 4]).collect()
}

/// V: 0, 1, 2 and 3 V in turn, each step 4 ticks, and W at half of it, both 48 ticks long.
fn capture() -> Recording {
    let v = steps(&[0., 1., 2., 3., 2., 1., 0., 3., 0., 1., 3., 1.]);
    let w = v.iter().map(|v| v / 2.0).collect();
    let one = Ratio::ONE;
    recording(
        vec![analog("V", one, vec![], v), analog("W", one, vec![], w)],
        48,
    )
}

fn settings(derived: Vec<Derive>) -> Settings {
    Settings {
        derived,
        level: 1,
        ..Settings::default()
    }
}

fn converted(
    open: &dyn Fn() -> Recording,
    settings: &Settings,
) -> Result<(Vec<u8>, Header), convert::Error> {
    let mut out = Cursor::new(Vec::new());
    let made = convert::convert(&|| Ok(open()), settings, &Quiet, &mut out)?;
    let out = out.into_inner();
    let (_, back) = read(Arc::new(out.clone())).unwrap();
    verify(&out[..], back).unwrap();
    Ok((out, made.header))
}

/// Channel `name` of `file`: its shaping, and its edges and gaps whole.
fn digital(file: &[u8], name: &str) -> (Shaping, Digital, Vec<i64>) {
    let (_, recording) = read(Arc::new(file.to_vec())).unwrap();
    let mut channels = recording.channels.into_iter();
    let c = channels.find(|c| c.name == name).unwrap();
    let ChannelData::Digital(mut d) = c.data else {
        panic!("{name} is analog")
    };
    let edges = std::mem::replace(&mut d.edges, Box::new(std::iter::empty())).collect();
    (c.shaping, d, edges)
}

/// The level at each of `ticks`, the first where it starts.
fn known(d: &Digital, edges: &[i64], ticks: Range<i64>) -> Vec<Option<bool>> {
    let mut level = d.initial;
    let ended = |t: i64| d.gaps.iter().find(|g| g.to == t);
    let mut out = Vec::new();
    for t in ticks {
        level = ended(t).map_or(level, |g| g.level)
            ^ (edges.iter().filter(|&&e| e == t).count() % 2 == 1);
        let gap = d.gaps.iter().any(|g| (g.from..g.to).contains(&t));
        out.push((!gap && t < d.end).then_some(level));
    }
    out
}

fn of(name: &str, low: &str, high: &str) -> Option<Levels> {
    Some(Levels {
        of: name.into(),
        low: low.into(),
        high: high.into(),
    })
}

/// A channel of `samples`, from `first`, in runs as `breaks` start them, against a loop that takes
/// every sample in turn and says the level at each tick from the last one there.
#[test]
fn its_level_is_what_a_loop_over_the_samples_gives() {
    let mut rng = fastrand::Rng::with_seed(0x7e5);
    let mut seen = [0u32; 6];
    for case in 0..2_000 {
        let count = rng.u64(1..60);
        let (num, den) = [(1, 1), (4, 1), (5, 2), (7, 4), (10, 3), (13, 5)][rng.usize(..6)];
        let period = Ratio::new(num, den).unwrap();
        let grid = Grid::new(period, None).unwrap();
        let first = rng.i64(0..20);
        let mut run = grid.first_run(first, 0);
        let (mut breaks, mut at): (Vec<Break>, _) = (Vec::new(), vec![grid.start(run)]);
        for i in 1..count {
            if rng.u8(..8) == 0 {
                let (lost, next) = (rng.u64(..3), grid.place(run, i));
                // After what was lost, or a pause of any length: none, or from the last sample on.
                let from = match lost {
                    0 => at[at.len() - 1],
                    lost => grid.place(run, i + lost - 1) + 1,
                };
                let (tick, phase) = grid.split(from + rng.i128(0..3 * (next - at[at.len() - 1])));
                run = Break::new(i, tick, lost);
                run.phase = phase;
                breaks.push(run);
            }
            at.push(grid.place(run, i));
        }
        let (low, high) = {
            let (a, b) = (rng.i32(-4..5), rng.i32(-4..5));
            (a.min(b), a.max(b))
        };
        let samples: Vec<f32> = (0..count)
            .map(|_| match rng.u8(..6) {
                0 => f32::NAN,
                _ => rng.i32(-5..6) as f32,
            })
            .collect();
        // It can end before the last sample's time does.
        let length = grid.floor(at[at.len() - 1]) + rng.i64(1..9);

        // The loop: each tick takes the level after the last sample that says one of those that lie
        // in it, or after the last before it, for as long as that one's time runs.
        let mut want = vec![None; length as usize];
        let mut level = None;
        for (i, (&x, &place)) in samples.iter().zip(&at).enumerate() {
            let next = breaks.iter().find(|b| b.index == i as u64 + 1);
            if breaks.iter().any(|b| b.index == i as u64) {
                level = None;
            }
            if x >= high as f32 {
                level = Some(true);
            } else if x <= low as f32 {
                level = Some(false);
            }
            let whole = grid.step() as i128;
            let ends = next.map_or(place + whole, |b| (place + whole).min(grid.start(*b)));
            // The tick a sample lies in is its own, even where its time ends there.
            let (tick, ends) = (
                grid.floor(place),
                grid.floor(ends).max(grid.floor(place) + 1),
            );
            for t in tick..ends.min(length) {
                want[t as usize] = level.or(want[t as usize]);
            }
        }

        let v = || analog_from(first, period, breaks.clone(), samples.clone());
        let asked = settings(vec![between(
            "RX",
            "V",
            &low.to_string(),
            &format!("{high} V"),
        )]);
        let (file, _) = converted(&|| recording(vec![v()], length), &asked)
            .unwrap_or_else(|e| panic!("{case}: {e}"));
        let (shaping, d, edges) = digital(&file, "RX");
        let got = known(&d, &edges, 0..length);
        assert_eq!(
            got, want,
            "{case}: {low}..{high} {samples:?} {at:?} {breaks:?} {:?} {edges:?}",
            d.gaps
        );
        assert_eq!(shaping.levels, of("V", &low.to_string(), &high.to_string()));

        // The viewers count the edges before there is a channel of them.
        let view = view::Recording::open(Arc::new(file), view::Cache::new(0)).unwrap();
        let [low, high] = [low, high].map(f64::from);
        let never = AtomicBool::new(false);
        let (at, tails) = (Thresholds { low, high }, Tails::default());
        let crossings = Crossings::new(&view, 0, at, &tails, &never).unwrap();
        let counted = crossings.count(0..u64::MAX).unwrap();
        assert_eq!(counted, edges.len() as u64, "{case}: {breaks:?}");
        // What the cases cover.
        seen[0] += u32::from(!edges.is_empty());
        seen[1] += u32::from(d.gaps.iter().any(|g| g.from == 0));
        seen[2] += u32::from(d.gaps.iter().any(|g| g.from > 0));
        seen[3] += u32::from(d.end == 0);
        seen[4] += u32::from(edges.iter().any(|e| breaks.iter().any(|b| b.tick == *e)));
        seen[5] += u32::from(low == high);
    }
    assert!(seen.iter().all(|&n| n > 10), "{seen:?}");
}

fn analog_from(first: i64, period: Ratio, breaks: Vec<Break>, samples: Vec<f32>) -> Channel {
    let mut c = analog("V", period, breaks, samples);
    if let ChannelData::Analog(a) = &mut c.data {
        a.first = first;
    }
    c
}

/// Where V crosses 1 V and 3 V in `capture`: it starts low.
const EDGES: [i64; 6] = [12, 20, 28, 32, 40, 44];

#[test]
fn it_can_be_of_a_channel_worked_out_too() {
    let asked = vec![
        sensor("I", "V"),
        two("P", "V", "I", |from| Rule::Power { from }),
        two("D", "V", "W", |from| Rule::Difference { from }),
        between("OF_V", "V", "1", "3"),
        between("OF_I", "I", "10 mA", "0.03 A"),
        between("OF_P", "P", "15 mW", "80 mW"),
        between("OF_D", "D", "500 mV", "1.5"),
    ];
    let (file, header) = converted(&capture, &settings(asked)).unwrap();
    for (name, levels) in [
        ("OF_V", of("V", "1", "3")),
        ("OF_I", of("I", "0.01", "0.03")),
        ("OF_P", of("P", "0.015", "0.08")),
        ("OF_D", of("D", "0.5", "1.5")),
    ] {
        let (shaping, d, edges) = digital(&file, name);
        assert_eq!(edges, EDGES, "{name}");
        assert_eq!((d.initial, d.end, d.gaps), (false, 48, vec![]), "{name}");
        assert_eq!(shaping, Shaping::default().with_levels(levels), "{name}");
    }
    let names: Vec<&str> = header.channels.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["V", "W", "OF_V", "OF_I", "OF_P", "OF_D"]);
    assert_eq!(header.derived.len(), 3);

    // Its two channels weren't sampled at the same times, though what a cut keeps of them was.
    let apart = || {
        let mut r = capture();
        let ChannelData::Analog(a) = &mut r.channels[1].data else {
            unreachable!()
        };
        (a.breaks, a.count) = (vec![Break::new(30, 32, 0)], 40);
        r
    };
    let d = || two("D", "V", "W", |from| Rule::Difference { from });
    let mut asked = settings(vec![d()]);
    asked.keep_all = (None, Some("20".into()));
    converted(&apart, &asked).unwrap();
    asked.derived.push(between("RX", "D", "0", "1"));
    let refused = converted(&apart, &asked).unwrap_err().to_string();
    assert_eq!(refused, "D: V and W weren't sampled at the same times");

    // Nor of one a later version's operation gives.
    let later = || {
        let mut r = capture();
        let mut sum = Derived::subtract("S", "V", "V", "W");
        sum.op = Op::Other("add".into());
        r.derived.push(sum);
        r
    };
    let asked = settings(vec![between("RX", "S", "0", "1")]);
    let refused = converted(&later, &asked).unwrap_err().to_string();
    assert_eq!(refused, "RX: this version can't work out S");
}

/// A cut keeps the edges of the whole capture, and so the level at the cut, where V lies between.
#[test]
fn a_cut_keeps_the_whole_captures_edges() {
    let mut cut = settings(vec![between("RX", "V", "1", "3")]);
    let at = |t: i64| Some(t.to_string());
    cut.keeps = vec![("RX".into(), at(18), at(30))];
    let (file, _) = converted(&capture, &cut).unwrap();
    let (shaping, d, edges) = digital(&file, "RX");
    assert_eq!(
        (d.initial, d.end, d.gaps, edges),
        (true, 30, vec![], vec![20, 28])
    );
    assert_eq!(shaping.levels, of("V", "1", "3"));
    let kept = shaping.kept.unwrap();
    assert_eq!((kept.from, kept.to), (18, 30));

    (cut.keeps, cut.keep_all) = (vec![], (at(18), None));
    let (file, _) = converted(&capture, &cut).unwrap();
    let (_, d, edges) = digital(&file, "RX");
    assert_eq!((d.initial, edges), (true, EDGES[1..].to_vec()));
}

#[test]
fn it_moves_with_its_channel_unless_it_is_moved_itself() {
    let moved = |offsets: &[(&str, &str)]| {
        let mut settings = settings(vec![sensor("I", "V"), between("RX", "I", "0", "0.03")]);
        let own = |&(name, by): &(&str, &str)| (name.to_owned(), by.to_owned());
        settings.offsets = offsets.iter().map(own).collect();
        let (file, _) = converted(&capture, &settings).unwrap();
        let offset = digital(&file, "RX").0.offset;
        offset.map_or(0, |o| o.ticks)
    };
    assert_eq!(moved(&[("W", "7")]), 0);
    assert_eq!(moved(&[("V", "7")]), 7);
    assert_eq!(moved(&[("V", "7"), ("RX", "-3")]), -3);
}

#[test]
fn a_stop_ends_the_count_of_its_edges() {
    struct Stopped(Arc<AtomicBool>);
    impl Progress for Stopped {
        fn start(&self, _: Pass<'_>, _: u64) -> Step {
            Arc::new(|_| {})
        }
        fn stop(&self) -> Option<Arc<AtomicBool>> {
            Some(Arc::clone(&self.0))
        }
    }
    let taken = Arc::new(AtomicUsize::new(0));
    let open = || {
        let mut r = recording(vec![analog("V", Ratio::ONE, vec![], vec![])], 1 << 20);
        if let ChannelData::Analog(a) = &mut r.channels[0].data {
            let taken = Arc::clone(&taken);
            a.count = 1 << 20;
            a.samples = Samples::F32(Box::new((0..1 << 20).map(move |_| {
                taken.fetch_add(1, Ordering::Relaxed);
                0.0
            })));
        }
        Ok(r)
    };
    let stop = Stopped(Arc::new(AtomicBool::new(true)));
    let asked = settings(vec![between("RX", "V", "1", "3")]);
    let made = convert::convert(&open, &asked, &stop, &mut Cursor::new(Vec::new()));
    assert!(matches!(made, Err(convert::Error::Stopped)));
    assert_eq!(taken.load(Ordering::Relaxed), 1 << 16);
}

fn input(file: &[u8], stem: &str) -> Result<Input, merge::Error> {
    Input::read(Arc::new(file.to_vec()), stem)
}

fn changed(file: &[u8], change: &Change) -> Result<(Vec<u8>, Header), merge::Error> {
    let mut out = Cursor::new(Vec::new());
    let header = worked(
        input(file, "old")?,
        change,
        "new.tickwave",
        &Quiet,
        &mut out,
    )?;
    let out = out.into_inner();
    let (_, back) = read(Arc::new(out.clone())).unwrap();
    verify(&out[..], back).unwrap();
    Ok((out, header))
}

fn adding(add: Vec<Derive>) -> Change {
    Change {
        add,
        ..Change::default()
    }
}

#[test]
fn added_to_a_finished_recording_it_is_as_if_converted_with_it() {
    let i = || sensor("I", "V");
    let rx = || between("RX", "V", "1", "3");
    let of_i = || between("OF_I", "I", "10mA", "30mA");
    let (file, _) = converted(&capture, &settings(vec![i()])).unwrap();
    let (_, want) = converted(&capture, &settings(vec![i(), rx(), of_i()])).unwrap();
    let (_, got) = changed(&file, &adding(vec![rx(), of_i()])).unwrap();
    assert_eq!(got.content_id, want.content_id);
    assert_eq!(
        serde_json::to_value(&got.channels).unwrap(),
        serde_json::to_value(&want.channels).unwrap()
    );
    // Along with the channel it's of.
    let (bare, _) = converted(&capture, &settings(vec![])).unwrap();
    let (_, got) = changed(&bare, &adding(vec![rx(), of_i(), i()])).unwrap();
    assert_eq!(got.content_id, want.content_id);

    // Of what a cut one still holds: V lies between at its start, and the level isn't known.
    let mut cut = settings(vec![]);
    cut.keeps = vec![("V".into(), Some("18".into()), Some("30".into()))];
    cut.offsets = vec![("V".into(), "5".into())];
    let (file, _) = converted(&capture, &cut).unwrap();
    let (file, header) = changed(&file, &adding(vec![rx()])).unwrap();
    let (shaping, d, edges) = digital(&file, "RX");
    let gap = Gap {
        from: 18,
        to: 20,
        level: false,
    };
    assert_eq!(
        (d.initial, d.end, d.gaps, edges),
        (false, 30, vec![gap], vec![28])
    );
    let v = header.channels[0].shaping.clone();
    assert_eq!(shaping, v.with_levels(of("V", "1", "3")));
}

#[test]
fn it_is_taken_out_as_other_channels_worked_out_are() {
    let rx = |high: &str| between("RX", "V", "1", high);
    let (_, bare) = converted(&capture, &settings(vec![])).unwrap();
    let (file, _) = converted(&capture, &settings(vec![rx("3")])).unwrap();
    let removing = |add: Vec<Derive>| Change {
        remove: vec!["RX".into()],
        ..adding(add)
    };
    let (_, without) = changed(&file, &removing(vec![])).unwrap();
    assert_eq!(without.content_id, bare.content_id);
    assert_eq!(without.channels.len(), 2);
    let (again, header) = changed(&file, &removing(vec![rx("2")])).unwrap();
    assert_eq!(header.channels.len(), 3);
    let (shaping, _, edges) = digital(&again, "RX");
    assert_eq!(shaping.levels, of("V", "1", "2"));
    assert_eq!(edges, [8, 20, 28, 32, 40, 44]);
    let sensor = changed(&file, &removing(vec![sensor("RX", "V")])).unwrap();
    assert_eq!((sensor.1.channels.len(), sensor.1.derived.len()), (2, 1));

    // A digital channel that doesn't say so may be one that was recorded.
    let (_, mut recorded) = read(Arc::new(file)).unwrap();
    for c in &mut recorded.channels {
        c.shaping.levels = None;
    }
    let recorded = encode(recorded, &Options::default()).unwrap();
    let refused = changed(&recorded, &removing(vec![])).err().unwrap();
    assert!(matches!(refused, merge::Error::NotWorkedOut(name) if name == "RX"));
}

#[test]
fn it_says_what_it_is_of_only_where_that_comes_along() {
    let asked = vec![
        sensor("I", "V"),
        sensor("J", "W"),
        two("D", "V", "W", |from| Rule::Difference { from }),
        between("RX", "I", "0.01", "0.03"),
        between("CK", "V", "1", "3"),
    ];
    let (file, _) = converted(&capture, &settings(asked)).unwrap();
    let stated = |file: &[u8], name: &str| {
        let (shaping, _, edges) = digital(file, name);
        assert_eq!(edges, EDGES, "{name}");
        shaping.levels
    };
    let remove = Change {
        remove: vec!["I".into()],
        ..Change::default()
    };
    let (without, _) = changed(&file, &remove).unwrap();
    assert_eq!(stated(&without, "RX"), None);
    assert_eq!(stated(&without, "CK"), of("V", "1", "3"));
    // Another I isn't the one RX was worked out from.
    let other = Change {
        add: vec![
            two("I", "V", "W", |from| Rule::Difference { from }),
            between("LATER", "I", "0.5", "1.5"),
        ],
        ..remove
    };
    let (other, _) = changed(&file, &other).unwrap();
    assert_eq!(stated(&other, "RX"), None);
    assert_eq!(stated(&other, "LATER"), of("I", "0.5", "1.5"));
    // Only what is added, and all that it takes.
    for (of, takes) in [("J", &["W", "NEW"][..]), ("D", &["V", "W", "NEW"])] {
        let alone = Change {
            alone: true,
            ..adding(vec![between("NEW", of, "0.005", "0.015")])
        };
        let (alone, header) = changed(&file, &alone).unwrap();
        let names: Vec<&str> = header.channels.iter().map(|c| c.name.as_str()).collect();
        let (shaping, ..) = digital(&alone, "NEW");
        assert_eq!((&names[..], shaping.levels), (takes, None), "of {of}");
    }

    // Two of them, the second without V; its RX and CK are of nothing there.
    let merged = |second: &[(&str, &str)]| {
        let open = || Ok(vec![input(&file, "a")?, input(&file, "b")?]);
        let own = |&(name, new): &(&str, &str)| (name.to_owned(), Some(new.to_owned()));
        let settings = merge::Settings {
            inputs: vec![
                InputSettings::default(),
                InputSettings {
                    channels: second.iter().map(own).collect(),
                    ..InputSettings::default()
                },
            ],
            ..merge::Settings::default()
        };
        let mut out = Cursor::new(Vec::new());
        let made = merge::merge(&open, &settings, &Quiet, &mut out).unwrap();
        let out = out.into_inner();
        let against = (0..2).map(|_| read(Arc::new(file.clone())).unwrap().1);
        verify(
            &out[..],
            merge::expected(&made.header, against.collect()).unwrap(),
        )
        .unwrap();
        out
    };
    let whole = merged(&[]);
    assert_eq!(stated(&whole, "RX"), of("I", "0.01", "0.03"));
    assert_eq!(stated(&whole, "b/RX"), of("b/I", "0.01", "0.03"));
    assert_eq!(stated(&whole, "b/CK"), of("b/V", "1", "3"));
    let some = merged(&[("V", "SUPPLY"), ("RX", "B"), ("CK", "C")]);
    assert_eq!(stated(&some, "C"), of("SUPPLY", "1", "3"));
    let none = merged(&[("RX", "B"), ("CK", "C")]);
    assert_eq!((stated(&none, "B"), stated(&none, "C")), (None, None));
    assert_eq!(stated(&none, "CK"), of("V", "1", "3"));

    let mut out = Cursor::new(Vec::new());
    trim(
        &|| input(&file, "a"),
        14..42,
        "part.tickwave",
        &Quiet,
        &mut out,
    )
    .unwrap();
    let (shaping, d, edges) = digital(out.get_ref(), "RX");
    assert_eq!(shaping.levels, of("I", "0.01", "0.03"));
    assert_eq!((d.initial, edges), (true, EDGES[1..5].to_vec()));
}
